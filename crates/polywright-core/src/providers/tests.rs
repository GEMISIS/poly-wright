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
