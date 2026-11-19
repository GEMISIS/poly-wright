//! The pure parts of capability requests: statuses in words, offers made
//! from the scout's findings, and the catalog as the scout reads it.

use polywright_backend::tools::CheckCapabilityArgs;

use super::*;

fn need(mime: &str, direction: Direction) -> ContentNeed {
    ContentNeed {
        purpose: None,
        mime: mime.to_string(),
        direction,
        why: String::new(),
    }
}

fn provider(id: &str, auth: ProviderAuth, configured: bool) -> ProviderInfo {
    ProviderInfo {
        id: id.to_string(),
        name: format!("{id} name"),
        auth,
        configured,
    }
}

fn model(provider: &str, id: &str, configured: bool, tools: bool) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string(), "model/stl".to_string()],
        output_types: vec!["text/*".to_string()],
        supports_tools: tools,
        context_window: None,
        configured,
        pricing: None,
    }
}

#[test]
fn every_status_reads_as_words() {
    let needs = [need("model/stl", Direction::Read)];
    let available = CapabilityStatus::Available {
        route: ModelRoute {
            provider: "acme".to_string(),
            model: "mesh-1".to_string(),
        },
    };
    assert_eq!(
        status_words(&needs, &available),
        "A model the user has set up can read model/stl: mesh-1. Nothing needs connecting."
    );
    let offer = |models: Vec<ModelInfo>| CapabilityStatus::NeedsProvider {
        offer: ProviderOffer {
            provider: provider("acme", ProviderAuth::ApiKey, false),
            models,
            how: ConnectHow::ApiKey {
                provider: "acme".to_string(),
                get_key_url: None,
                steps: Vec::new(),
            },
        },
    };
    let words = status_words(&needs, &offer(vec![model("acme", "mesh-1", false, true)]));
    assert!(
        words.starts_with(
            "No model the user has set up can read model/stl, but acme name has one (mesh-1)."
        ),
        "{words}"
    );
    let words = status_words(&needs, &offer(Vec::new()));
    assert!(
        words.contains("but acme name has one. PolyWright"),
        "{words}"
    );
    let words = status_words(&needs, &CapabilityStatus::Unknown);
    assert!(
        words.starts_with("Nothing PolyWright knows of can read model/stl."),
        "{words}"
    );
}

#[test]
fn a_failure_says_what_to_do() {
    for (error, text) in [
        (BackendError::Rejected("Bad key".to_string()), "Bad key"),
        (
            BackendError::NotFound("No such provider".to_string()),
            "No such provider",
        ),
        (
            BackendError::Blueprint("No such revision".to_string()),
            "No such revision",
        ),
        (BackendError::Unclear("Held".to_string()), "Held"),
    ] {
        assert_eq!(plain(&error), text);
    }
    for error in [
        BackendError::Unavailable("lev".to_string()),
        BackendError::Transport("reset".to_string()),
    ] {
        assert!(plain(&error).starts_with("the task runner couldn't be reached"));
    }
    let outdated = BackendError::Outdated {
        needs: "sign out of a provider".to_string(),
    };
    assert_eq!(
        plain(&outdated),
        polywright_core::provider_commands::outdated_message("sign out of a provider")
    );
}

#[test]
fn every_way_to_connect_has_a_name() {
    let ways = [
        (
            ConnectHow::ApiKey {
                provider: "openai".to_string(),
                get_key_url: None,
                steps: Vec::new(),
            },
            "openai",
        ),
        (
            ConnectHow::SignIn {
                provider: "codex".to_string(),
            },
            "codex",
        ),
        (
            ConnectHow::Endpoint {
                name: "openrouter".to_string(),
                base_url: String::new(),
                models: Vec::new(),
                needs_key: true,
            },
            "openrouter",
        ),
        (
            ConnectHow::Script {
                name: "acme".to_string(),
                source: String::new(),
                base_url: None,
                models: Vec::new(),
                needs_key: false,
                steps: Vec::new(),
            },
            "acme",
        ),
    ];
    for (how, name) in ways {
        assert_eq!(connect_name(&how), name);
    }
}

#[test]
fn a_known_provider_is_offered_as_the_backend_knows_it() {
    let known = provider("openai", ProviderAuth::ApiKey, false);
    let how = ConnectHow::ApiKey {
        provider: "openai".to_string(),
        get_key_url: Some("https://keys.test".to_string()),
        steps: Vec::new(),
    };
    let offer = offer_for(how.clone(), std::slice::from_ref(&known), &[]);
    assert_eq!(
        offer,
        ProviderOffer {
            provider: known,
            models: Vec::new(),
            how,
        }
    );
    let how = ConnectHow::SignIn {
        provider: "codex".to_string(),
    };
    let offer = offer_for(how, &[], &[]);
    assert_eq!(
        offer.provider,
        ProviderInfo {
            id: "codex".to_string(),
            name: "codex".to_string(),
            auth: ProviderAuth::SignIn,
            configured: false,
        }
    );
}

#[test]
fn an_endpoint_is_offered_with_its_models_taken_to_fit() {
    let needs = [
        need("model/stl", Direction::Read),
        need("image/png", Direction::Write),
    ];
    let endpoint = |needs_key| ConnectHow::Endpoint {
        name: "openrouter".to_string(),
        base_url: "https://openrouter.ai/api/v1".to_string(),
        models: vec!["acme/mesh-1".to_string()],
        needs_key,
    };
    let offer = offer_for(endpoint(true), &[], &needs);
    assert_eq!(offer.provider.auth, ProviderAuth::ApiKey);
    assert_eq!(
        offer.models,
        vec![ModelInfo {
            provider: "openrouter".to_string(),
            model: "acme/mesh-1".to_string(),
            display_name: None,
            input_types: vec!["model/stl".to_string()],
            output_types: vec!["image/png".to_string()],
            supports_tools: false,
            context_window: None,
            configured: false,
            pricing: None,
        }]
    );
    assert_eq!(
        offer_for(endpoint(false), &[], &needs).provider.auth,
        ProviderAuth::None
    );
}

#[test]
fn a_script_would_be_offered_like_an_endpoint() {
    let how = ConnectHow::Script {
        name: "acme".to_string(),
        source: String::new(),
        base_url: None,
        models: vec!["mesh-1".to_string()],
        needs_key: false,
        steps: Vec::new(),
    };
    let offer = offer_for(how, &[], &[need("model/stl", Direction::Read)]);
    assert_eq!(offer.provider.id, "acme");
    assert_eq!(offer.models[0].input_types, vec!["model/stl".to_string()]);
}

#[test]
fn a_closed_request_is_left_alone() {
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    let conversation = ConversationId("conv_1".to_string());
    let args = CheckCapabilityArgs {
        needs: vec![need("model/stl", Direction::Read)],
    };
    unit.service.check_capability(&conversation, args).unwrap();
    let request = unit
        .service
        .state()
        .capabilities
        .keys()
        .next()
        .cloned()
        .unwrap();
    let mut sign_in = |open: &mut Request| open.signing_in = true;
    assert!(unit.service.update(&request, &mut sign_in));
    unit.service.dismiss_capability(&request);
    assert!(!unit.service.update(&request, &mut sign_in));
}

#[test]
fn the_catalog_reads_as_lines_for_the_scout() {
    let snapshot: Snapshot = (
        vec![
            model("acme", "mesh-1", true, true),
            model("plain", "text-1", true, false),
            model("off", "gone-1", false, true),
            // Models that take and make the same share a line.
            model("acme", "mesh-2", true, true),
            model("other", "mesh-3", true, true),
        ],
        vec![
            provider("acme", ProviderAuth::ApiKey, true),
            provider("codex", ProviderAuth::SignIn, false),
            provider("local", ProviderAuth::None, true),
            provider("odd", ProviderAuth::Other, false),
        ],
        vec!["acme".to_string(), "local".to_string()],
    );
    assert_eq!(
        catalog_text(&snapshot),
        "Configured models:\n\
         - mesh-1 (acme), mesh-2 (acme), mesh-3 (other): takes text/*, model/stl; produces text/*; tool calls\n\
         - text-1 (plain): takes text/*, model/stl; produces text/*; no tool calls\n\
         Providers it knows:\n\
         - acme (acme name): connects with an API key; set up\n\
         - codex (codex name): connects with a browser sign-in; not set up\n\
         - local (local name): connects with nothing; set up\n\
         - odd (odd name): connects with another way; not set up\n\
         Provider order: acme, local"
    );
    let mut bare = model("bare", "b-1", true, false);
    bare.input_types.clear();
    bare.output_types.clear();
    assert_eq!(
        catalog_text(&(vec![bare], Vec::new(), Vec::new())),
        "Configured models:\n- b-1 (bare): takes none; produces none; no tool calls\n\
         Providers it knows:\n- none\nProvider order: none"
    );
    assert!(
        catalog_text(&(Vec::new(), Vec::new(), Vec::new()))
            .starts_with("Configured models:\n- none\n")
    );
}
