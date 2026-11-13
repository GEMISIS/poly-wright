use super::*;

fn need(mime: &str, direction: Direction) -> ContentNeed {
    ContentNeed {
        purpose: None,
        mime: mime.to_string(),
        direction,
        why: format!("the task works with {mime}"),
    }
}

fn read(mime: &str) -> ContentNeed {
    need(mime, Direction::Read)
}

fn write(mime: &str) -> ContentNeed {
    need(mime, Direction::Write)
}

fn model(provider: &str, id: &str, inputs: &[&str], outputs: &[&str]) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: inputs.iter().map(|s| s.to_string()).collect(),
        output_types: outputs.iter().map(|s| s.to_string()).collect(),
        supports_tools: true,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

fn unconfigured(mut model: ModelInfo) -> ModelInfo {
    model.configured = false;
    model
}

fn without_tools(mut model: ModelInfo) -> ModelInfo {
    model.supports_tools = false;
    model
}

fn provider(id: &str, auth: ProviderAuth, configured: bool) -> ProviderInfo {
    ProviderInfo {
        id: id.to_string(),
        name: id.to_uppercase(),
        auth,
        configured,
    }
}

fn order(providers: &[&str]) -> Vec<String> {
    providers.iter().map(|s| s.to_string()).collect()
}

fn route(provider: &str, model: &str) -> CapabilityStatus {
    CapabilityStatus::Available {
        route: ModelRoute {
            provider: provider.to_string(),
            model: model.to_string(),
        },
    }
}

// ─── matches ─────────────────────────────────────────────────────────────────

#[test]
fn a_wildcard_subtype_covers_its_whole_type() {
    assert!(matches("model/*", "model/obj"));
    assert!(matches("image/*", "image/png"));
    assert!(!matches("model/*", "image/png"));
    assert!(!matches("image/*", "imagery/png"), "the type is whole");
    assert!(!matches("image/*", "image"), "a bare word has no subtype");
}

#[test]
fn the_any_pattern_covers_everything() {
    for mime in ["model/obj", "text/plain", "application/x-acme-scene"] {
        assert!(matches("*/*", mime), "{mime}");
        assert!(matches("*", mime), "{mime}");
    }
}

#[test]
fn an_exact_pattern_covers_only_its_own_type() {
    assert!(matches("application/pdf", "application/pdf"));
    assert!(!matches("application/pdf", "application/json"));
    assert!(!matches("model/obj", "model/*"), "a pattern is not a type");
}

#[test]
fn case_space_and_parameters_are_ignored() {
    assert!(matches(" Text/* ", "TEXT/Plain; charset=utf-8"));
    assert!(matches("text/plain;charset=utf-8", "text/plain"));
}

#[test]
fn an_empty_pattern_or_type_matches_nothing() {
    assert!(!matches("", "text/plain"));
    assert!(!matches("*/*", ""));
    assert!(!matches("  ", "  "));
}

#[test]
fn a_family_need_is_met_by_any_type_of_the_family() {
    assert!(overlaps("image/png", "image/*"), "a type of the family");
    assert!(overlaps("image/*", "image/*"));
    assert!(overlaps("*/*", "image/*"));
    assert!(overlaps("image/*", "image/png"), "what matches covers");
    assert!(!overlaps("video/mp4", "image/*"));
    assert!(
        !overlaps("image/png", "image/jpeg"),
        "an exact need is exact"
    );
    let models = [model("a", "brush", &["text/*"], &["image/webp"])];
    assert_eq!(
        check(&[write("image/*")], &models, &[], &[], false),
        route("a", "brush")
    );
}

// ─── check ───────────────────────────────────────────────────────────────────

#[test]
fn a_configured_model_that_fits_is_available() {
    let models = [
        model("anthropic", "claude", &["text/*", "image/*"], &["text/*"]),
        model("acme", "mesh-1", &["text/*", "model/*"], &["text/*"]),
    ];
    let status = check(&[read("model/obj")], &models, &[], &[], false);
    assert_eq!(status, route("acme", "mesh-1"));
}

#[test]
fn reading_and_writing_check_inputs_and_outputs() {
    let models = [
        model("a", "reads-png", &["image/png"], &["text/plain"]),
        model("b", "draws-png", &["text/plain"], &["image/png"]),
    ];
    assert_eq!(
        check(&[read("image/png")], &models, &[], &[], false),
        route("a", "reads-png")
    );
    assert_eq!(
        check(&[write("image/png")], &models, &[], &[], false),
        route("b", "draws-png")
    );
}

#[test]
fn every_need_must_fit_the_same_model() {
    let models = [
        model("a", "eyes", &["image/*"], &["text/*"]),
        model("b", "brush", &["text/*"], &["image/*"]),
        model("c", "both", &["image/*"], &["image/*"]),
    ];
    let needs = [read("image/jpeg"), write("image/png")];
    assert_eq!(check(&needs, &models, &[], &[], false), route("c", "both"));
}

#[test]
fn no_needs_take_the_best_configured_model() {
    let models = [model("a", "one", &[], &[]), model("b", "two", &[], &[])];
    assert_eq!(
        check(&[], &models, &[], &order(&["b"]), false),
        route("b", "two")
    );
}

#[test]
fn the_user_s_provider_order_decides_between_fitting_models() {
    let models = [
        model("openai", "gpt", &["image/*"], &["text/*"]),
        model("anthropic", "claude", &["image/*"], &["text/*"]),
        model("google", "gemini", &["image/*"], &["text/*"]),
    ];
    let needs = [read("image/png")];
    assert_eq!(
        check(
            &needs,
            &models,
            &[],
            &order(&["anthropic", "openai"]),
            false
        ),
        route("anthropic", "claude")
    );
    assert_eq!(
        check(&needs, &models, &[], &order(&["google"]), false),
        route("google", "gemini")
    );
    // A provider the order leaves out comes after every one it names, and
    // with no order at all the catalog's own order stands.
    assert_eq!(
        check(&needs, &models, &[], &order(&["meta", "openai"]), false),
        route("openai", "gpt")
    );
    assert_eq!(
        check(&needs, &models, &[], &[], false),
        route("openai", "gpt")
    );
}

#[test]
fn a_specialist_with_tools_prefers_a_model_with_tools() {
    let models = [
        without_tools(model("first", "plain", &["model/*"], &[])),
        model("second", "tooled", &["model/*"], &[]),
    ];
    let needs = [read("model/obj")];
    // Above the provider order: a model that cannot call tools cannot do the
    // specialist's work.
    let preferred = order(&["first", "second"]);
    assert_eq!(
        check(&needs, &models, &[], &preferred, true),
        route("second", "tooled")
    );
    assert_eq!(
        check(&needs, &models, &[], &preferred, false),
        route("first", "plain")
    );
    // A requirement, not a preference: a model that takes no tools never
    // fits, so with only that one the answer is that nothing does.
    let only_plain = [without_tools(model("first", "plain", &["model/*"], &[]))];
    assert_eq!(
        check(&needs, &only_plain, &[], &[], true),
        CapabilityStatus::Unknown
    );
    assert_eq!(
        check(&needs, &only_plain, &[], &[], false),
        route("first", "plain")
    );
}

#[test]
fn a_specialist_with_tools_needs_a_context_window_that_can_browse() {
    let windowed = |provider: &str, window: Option<u32>| ModelInfo {
        context_window: window,
        ..model(provider, "m", &["model/*"], &[])
    };
    let needs = [read("model/obj")];
    let preferred = order(&["small", "big", "unknown"]);
    let models = [
        windowed("small", Some(BROWSING_CONTEXT - 1)),
        windowed("big", Some(BROWSING_CONTEXT)),
        windowed("unknown", None),
    ];
    assert_eq!(
        check(&needs, &models, &[], &preferred, true),
        route("big", "m")
    );
    // A specialist with no tools may use the small window.
    assert_eq!(
        check(&needs, &models, &[], &preferred, false),
        route("small", "m")
    );
    assert!(can_browse(&models[1]) && can_browse(&models[2]));
    assert!(!can_browse(&models[0]));
}

#[test]
fn a_configured_model_wins_over_a_better_ranked_unconfigured_one() {
    let models = [
        unconfigured(model("acme", "mesh-pro", &["model/*"], &[])),
        model("local", "mesh-lite", &["model/obj"], &[]),
    ];
    let providers = [provider("acme", ProviderAuth::ApiKey, false)];
    assert_eq!(
        check(
            &[read("model/obj")],
            &models,
            &providers,
            &order(&["acme"]),
            true
        ),
        route("local", "mesh-lite")
    );
}

#[test]
fn an_unconfigured_provider_with_a_fitting_model_is_offered() {
    let models = [
        model("anthropic", "claude", &["text/*", "image/*"], &["text/*"]),
        unconfigured(model("acme", "mesh-1", &["model/*"], &["text/*"])),
        unconfigured(model("acme", "chat", &["text/*"], &["text/*"])),
        unconfigured(model("acme", "mesh-2", &["model/obj"], &["text/*"])),
    ];
    let providers = [
        provider("anthropic", ProviderAuth::ApiKey, true),
        provider("acme", ProviderAuth::ApiKey, false),
    ];
    let status = check(&[read("model/obj")], &models, &providers, &[], false);
    assert_eq!(
        status,
        CapabilityStatus::NeedsProvider {
            offer: ProviderOffer {
                provider: providers[1].clone(),
                models: vec![models[1].clone(), models[3].clone()],
                how: ConnectHow::ApiKey {
                    provider: "acme".to_string(),
                    get_key_url: None,
                    steps: Vec::new(),
                },
            },
        }
    );
}

#[test]
fn the_offer_follows_the_same_preferences() {
    let models = [
        unconfigured(without_tools(model("first", "a", &["model/*"], &[]))),
        unconfigured(model("second", "b", &["model/*"], &[])),
        unconfigured(model("third", "c", &["model/*"], &[])),
    ];
    let providers = [
        provider("first", ProviderAuth::ApiKey, false),
        provider("second", ProviderAuth::SignIn, false),
        provider("third", ProviderAuth::ApiKey, false),
    ];
    let needs = [read("model/obj")];
    let offered = |status: CapabilityStatus| match status {
        CapabilityStatus::NeedsProvider { offer } => (offer.provider.id, offer.how),
        other => (
            format!("{other:?}"),
            ConnectHow::SignIn {
                provider: String::new(),
            },
        ),
    };
    assert_eq!(
        offered(check(
            &needs,
            &models,
            &providers,
            &order(&["third"]),
            false
        )),
        (
            "third".to_string(),
            ConnectHow::ApiKey {
                provider: "third".to_string(),
                get_key_url: None,
                steps: Vec::new(),
            }
        )
    );
    // Tools first, so `first` is passed over and `second` signs in.
    assert_eq!(
        offered(check(&needs, &models, &providers, &[], true)),
        (
            "second".to_string(),
            ConnectHow::SignIn {
                provider: "second".to_string()
            }
        )
    );
}

#[test]
fn a_provider_that_cannot_be_connected_is_not_offered() {
    let models = [
        unconfigured(model("ollama", "llava", &["model/*"], &[])),
        unconfigured(model("mystery", "m", &["model/*"], &[])),
        unconfigured(model("ghost", "g", &["model/*"], &[])),
        unconfigured(model("acme", "mesh", &["model/*"], &[])),
    ];
    // `ollama` takes no key, `mystery` connects some way this build has no
    // name for, and `ghost` is not a provider Leviath lists at all.
    let providers = [
        provider("ollama", ProviderAuth::None, false),
        provider("mystery", ProviderAuth::Other, false),
        provider("acme", ProviderAuth::ApiKey, false),
    ];
    let needs = [read("model/obj")];
    let status = check(&needs, &models, &providers, &[], false);
    assert_eq!(
        status,
        CapabilityStatus::NeedsProvider {
            offer: ProviderOffer {
                provider: providers[2].clone(),
                models: vec![models[3].clone()],
                how: ConnectHow::ApiKey {
                    provider: "acme".to_string(),
                    get_key_url: None,
                    steps: Vec::new(),
                },
            },
        }
    );
    assert_eq!(
        check(&needs, &models[..3], &providers, &[], false),
        CapabilityStatus::Unknown
    );
}

#[test]
fn nothing_that_fits_is_unknown() {
    let models = [
        model("anthropic", "claude", &["text/*", "image/*"], &["text/*"]),
        unconfigured(model("openai", "gpt", &["text/*"], &["text/*"])),
    ];
    let providers = [provider("openai", ProviderAuth::ApiKey, false)];
    assert_eq!(
        check(&[read("model/obj")], &models, &providers, &[], true),
        CapabilityStatus::Unknown
    );
    assert_eq!(
        check(&[read("model/obj")], &[], &[], &[], false),
        CapabilityStatus::Unknown
    );
}

// ─── serde ───────────────────────────────────────────────────────────────────

#[test]
fn the_types_round_trip_through_json() {
    let offer = ProviderOffer {
        provider: provider("openrouter", ProviderAuth::ApiKey, false),
        models: vec![model("openrouter", "mesh", &["model/*"], &["text/*"])],
        how: ConnectHow::Endpoint {
            name: "openrouter".to_string(),
            base_url: "https://openrouter.ai/api/v1".to_string(),
            models: vec!["mesh".to_string()],
            needs_key: true,
        },
    };
    let statuses = [
        route("a", "b"),
        CapabilityStatus::NeedsProvider { offer },
        CapabilityStatus::Unknown,
    ];
    for status in statuses {
        let text = serde_json::to_string(&status).unwrap();
        let back: CapabilityStatus = serde_json::from_str(&text).unwrap();
        assert_eq!(back, status, "{text}");
    }
    for outcome in [
        ConnectOutcome::Done,
        ConnectOutcome::OpenInBrowser {
            url: "http://127.0.0.1:1455/auth".to_string(),
        },
    ] {
        let text = serde_json::to_string(&outcome).unwrap();
        let back: ConnectOutcome = serde_json::from_str(&text).unwrap();
        assert_eq!(back, outcome, "{text}");
    }
    let finding = ScoutFinding {
        summary: "Acme serves a mesh model".to_string(),
        how: ConnectHow::Script {
            name: "acme".to_string(),
            source: "fn inference(state, request) { () }".to_string(),
            base_url: Some("https://api.acme.dev".to_string()),
            models: vec!["mesh-1".to_string()],
            needs_key: true,
            steps: Vec::new(),
        },
        sources: vec!["https://acme.dev/docs".to_string()],
        serves: vec!["mesh".to_string()],
    };
    let back: ScoutFinding =
        serde_json::from_str(&serde_json::to_string(&finding).unwrap()).unwrap();
    assert_eq!(back, finding);
    // An older finding, which never said what its models serve.
    let older = serde_json::json!({
        "summary": "x",
        "how": {"kind": "sign_in", "provider": "codex"},
    });
    let older: ScoutFinding = serde_json::from_value(older).unwrap();
    assert_eq!(older.serves, Vec::<String>::new());
}

#[test]
fn the_wire_words_are_snake_case_and_optional_fields_default() {
    assert_eq!(
        serde_json::to_value(read("model/obj")).unwrap()["direction"],
        "read"
    );
    assert_eq!(
        serde_json::to_value(ProviderAuth::ApiKey).unwrap(),
        "api_key"
    );
    let how: ConnectHow =
        serde_json::from_str(r#"{"kind":"endpoint","name":"or","base_url":"https://x"}"#).unwrap();
    assert_eq!(
        how,
        ConnectHow::Endpoint {
            name: "or".to_string(),
            base_url: "https://x".to_string(),
            models: vec![],
            needs_key: false,
        }
    );
    let need: ContentNeed = serde_json::from_str(r#"{"mime":"a/b","direction":"write"}"#).unwrap();
    assert_eq!(need.why, "");
    let model: ModelInfo = serde_json::from_str(r#"{"provider":"p","model":"m"}"#).unwrap();
    assert_eq!(
        (
            model.supports_tools,
            model.configured,
            model.input_types.len()
        ),
        (false, false, 0)
    );
    let finding: ScoutFinding =
        serde_json::from_str(r#"{"summary":"s","how":{"kind":"api_key","provider":"p"}}"#).unwrap();
    assert_eq!(finding.sources, Vec::<String>::new());
    assert_eq!(
        finding.how,
        ConnectHow::ApiKey {
            provider: "p".to_string(),
            get_key_url: None,
            steps: Vec::new(),
        }
    );
}

#[test]
fn a_price_reads_as_a_rate_on_its_basis_and_nonsense_reads_as_none() {
    let price = |input: &str, output: &str| ModelPricing {
        input_per_mtok: input.to_string(),
        output_per_mtok: output.to_string(),
        unit: None,
    };
    assert_eq!(price("1.25", " 4.25 ").rate(), Some(("", 5_500_000)));
    assert_eq!(price("free", "1").rate(), None);
    assert_eq!(price("1", "-1").rate(), None);
    let per_image = |usd: &str| ModelPricing {
        unit: Some(super::UnitPrice {
            usd: usd.to_string(),
            unit: "IMAGE".to_string(),
            label: "img".to_string(),
        }),
        ..price("0", "0")
    };
    assert_eq!(per_image("0.04").rate(), Some(("IMAGE", 40_000)));
    assert_eq!(per_image("?").rate(), None);
}

#[test]
fn a_key_page_is_known_for_the_big_providers() {
    assert_eq!(
        guide("google").map(|guide| guide.key_url),
        Some("https://aistudio.google.com/apikey")
    );
    assert_eq!(guide("acme"), None);
    let google = provider("google", ProviderAuth::ApiKey, false);
    assert_eq!(
        connect_how(&google),
        Some(ConnectHow::ApiKey {
            provider: "google".to_string(),
            get_key_url: Some("https://aistudio.google.com/apikey".to_string()),
            steps: Vec::new(),
        })
    );
    for guide in PROVIDER_GUIDES {
        assert!(guide.key_url.starts_with("https://"), "{}", guide.provider);
        assert!(!guide.key_name.is_empty());
    }
}

#[test]
fn a_type_s_medium_is_its_first_half_in_lowercase() {
    assert_eq!(medium(" Image/PNG; q=1"), "image");
    assert_eq!(medium("audio/wav"), "audio");
    assert_eq!(medium(""), "");
}
