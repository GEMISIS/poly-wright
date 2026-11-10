use super::*;

#[test]
fn a_hidden_provider_never_appears_in_the_shown_list() {
    let ids: Vec<&str> = shown().map(|entry| entry.id).collect();
    assert_eq!(ids, ["openrouter", "codex"]);
    assert!(!is_shown("meta"));
    assert!(is_shown("codex"));
    assert!(!is_shown("nowhere"));
    assert_eq!(display_name("meta"), None);
    assert_eq!(display_name("nowhere"), None);
    assert_eq!(display_name("codex"), Some("ChatGPT (OpenAI)"));
    assert_eq!(display_name("openrouter"), Some("OpenRouter"));
}

#[test]
fn tiers_rank_the_catalog_and_unknown_last() {
    assert_eq!(tier("openrouter"), 0);
    assert_eq!(tier("codex"), 1);
    assert_eq!(tier("meta"), 2);
    assert_eq!(tier("nowhere"), usize::MAX);
    assert_eq!(entry(DEFAULT_PROVIDER).map(|entry| entry.tier), Some(0));
    assert!(entry("nowhere").is_none());
}

#[test]
fn an_api_key_provider_connects_with_its_key_page_and_steps() {
    let ConnectHow::ApiKey {
        provider,
        get_key_url,
        steps,
    } = entry("openrouter").unwrap().connect_how()
    else {
        panic!("OpenRouter takes a key");
    };
    assert_eq!(provider, "openrouter");
    assert_eq!(get_key_url.as_deref(), Some("https://openrouter.ai/keys"));
    assert_eq!(steps.len(), 4);
    assert!(matches!(
        entry("meta").unwrap().connect_how(),
        ConnectHow::ApiKey { steps, .. } if steps.is_empty()
    ));
}

#[test]
fn a_sign_in_provider_connects_by_signing_in() {
    assert_eq!(
        entry("codex").unwrap().connect_how(),
        ConnectHow::SignIn {
            provider: "codex".to_string()
        }
    );
}

#[test]
fn a_hidden_provider_is_never_named_and_the_user_s_own_is_named_by_its_id() {
    assert!(is_hidden("meta"));
    assert!(!is_hidden("openrouter"));
    assert!(!is_hidden("xai"));
    assert_eq!(named("meta", "that provider"), "that provider");
    assert_eq!(named("openrouter", "that provider"), "OpenRouter");
    assert_eq!(named("acme", "that provider"), "acme");
}

#[test]
fn the_sentence_names_only_shown_providers() {
    let text = connect_sentence();
    assert_eq!(
        text,
        "Add an OpenRouter key or sign in with ChatGPT in Settings."
    );
    assert!(!text.contains("Meta"));
}

#[test]
fn the_article_follows_the_first_letter() {
    assert_eq!(add_key("Groq"), "add a Groq key");
    assert_eq!(add_key("OpenRouter"), "add an OpenRouter key");
}

#[test]
fn with_nothing_shown_the_sentence_still_says_something() {
    assert_eq!(sentence_for(&[]), "Connect a model provider in Settings.");
    assert_eq!(
        sentence_for(&[entry("codex").unwrap()]),
        "Sign in with ChatGPT in Settings."
    );
}

#[test]
fn every_catalog_entry_connects_by_key_or_sign_in() {
    for entry in &CATALOG {
        assert!(
            matches!(entry.auth, ProviderAuth::ApiKey | ProviderAuth::SignIn),
            "{}",
            entry.id
        );
    }
}

#[test]
fn key_pages_and_names_agree_with_the_provider_guides() {
    for entry in &CATALOG {
        if let Some(guide) = crate::capability::guide(entry.id) {
            assert_eq!(entry.key_url, Some(guide.key_url), "{}", entry.id);
            assert_eq!(entry.key_name, guide.key_name, "{}", entry.id);
        }
    }
}

#[test]
fn a_pasted_key_is_checked_before_it_is_stored() {
    assert_eq!(key_problem(""), Some("Paste your API key first."));
    assert!(key_problem("sk or-v1 abc def").unwrap().contains("spaces"));
    assert!(key_problem("sk-short").unwrap().contains("too short"));
    assert_eq!(key_problem("sk-or-v1-0123456789"), None);
}
