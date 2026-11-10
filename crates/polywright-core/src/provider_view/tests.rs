use super::*;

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

#[test]
fn a_view_never_read_knows_no_standing() {
    let view = LeviathView::default();
    assert_eq!(view.standing("openrouter"), ProviderPreference::Unknown);
    let reports = reports(&|_| missing(), "openrouter", &view);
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
    assert_eq!(view.standing("meta"), ProviderPreference::Preferred);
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
    assert!(!reports.providers[0].is_ready_for_specialists);
}

#[test]
fn every_provider_connected_in_leviath_and_left_out_is_offered_but_a_hidden_one() {
    // The owner's config, 2026-11-10: an xAI key Leviath held, and an
    // order without xAI, so every Grok model was unreachable. xAI is not
    // one of PolyWright's providers; it is offered all the same, by the
    // name Leviath gives it. A hidden provider left out never is, and a
    // provider with nothing set up, or already in the order, is not.
    let mut xai = info("xai", true);
    xai.name = "xAI".to_string();
    let view = LeviathView::of(
        vec![
            info("openrouter", true),
            info("anthropic", true),
            info("google", true),
            info("meta", true),
            info("mistral", false),
            xai,
        ],
        names(&["openrouter", "anthropic", "openai", "google", "codex"]),
    );
    let reports = reports(&|_| key(), "openrouter", &view);
    assert_eq!(
        reports.specialists,
        vec![SpecialistStanding {
            provider: "xai".to_string(),
            name: "xAI".to_string(),
            standing: ProviderPreference::LeftOut {
                preference: names(&["openrouter", "anthropic", "openai", "google", "codex"])
            },
        }]
    );
    // It gets no provider row: those are PolyWright's own.
    assert!(reports.providers.iter().all(|row| row.id != "xai"));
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
    assert_eq!(reports.store_problem.as_deref(), Some("locked"));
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

#[test]
fn a_leviath_short_of_a_provider_is_said_in_polywright_s_words() {
    let raw = || BackendStatus::NeedsProvider {
        problem: "default_provider = 'anthropic' is not configured".to_string(),
        remedy: "Run `lev setup`".to_string(),
    };
    let view = LeviathView::default();
    let said = |found: &dyn Fn(&str) -> ProviderCredential| {
        let BackendStatus::NeedsProvider { problem, remedy } =
            leviath_status(raw(), &reports(found, "openrouter", &view))
        else {
            panic!("still short of a provider");
        };
        assert!(!problem.contains("anthropic"), "{problem}");
        assert!(!remedy.contains("lev setup"), "{remedy}");
        (problem, remedy)
    };

    let (problem, remedy) = said(&|_| missing());
    assert_eq!(problem, NO_PROVIDER);
    assert_eq!(remedy, providers::connect_sentence());

    let own = |id: &str| match id {
        "openrouter" => ProviderCredential::Key {
            origin: KeyOrigin::PolyWrightKeychain,
        },
        _ => missing(),
    };
    let (problem, remedy) = said(&own);
    assert!(problem.contains("your OpenRouter key"), "{problem}");
    assert_eq!(remedy, GIVE_KEY_REMEDY);

    let leviath = |id: &str| match id {
        "openrouter" => key(),
        _ => missing(),
    };
    let (problem, remedy) = said(&leviath);
    assert!(problem.contains("OpenRouter"), "{problem}");
    assert!(
        remedy.contains("Let specialists use OpenRouter"),
        "{remedy}"
    );

    let ready = BackendStatus::Ready {
        version: "lev 1.0.0".to_string(),
    };
    let any = reports(&|_| missing(), "openrouter", &view);
    assert_eq!(leviath_status(ready.clone(), &any), ready, "left as it is");
}

#[test]
fn a_leviath_left_without_a_provider_is_short_of_one_not_ready() {
    let ready = BackendStatus::Ready {
        version: "lev 1.0.0".to_string(),
    };
    let unread = LeviathView::default();
    assert!(unread.runs_specialists());
    assert_eq!(after_removal(ready.clone(), &unread), ready);
    let serving = LeviathView::of(vec![info("openrouter", true)], names(&["openrouter"]));
    assert!(serving.runs_specialists());
    assert_eq!(after_removal(ready.clone(), &serving), ready);
    let emptied = LeviathView::of(
        vec![info("openrouter", false), info("anthropic", true)],
        names(&["openrouter"]),
    );
    assert!(!emptied.runs_specialists());
    assert!(matches!(
        after_removal(ready, &emptied),
        BackendStatus::NeedsProvider { .. }
    ));
    let missing = BackendStatus::NotInstalled {
        hint: "install".to_string(),
    };
    assert_eq!(after_removal(missing.clone(), &emptied), missing);
}
