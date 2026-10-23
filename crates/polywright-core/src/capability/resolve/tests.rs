use super::*;
use crate::capability::{ConnectHow, ModelPricing, ProviderAuth};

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

fn priced(mut model: ModelInfo, input: &str, output: &str) -> ModelInfo {
    model.pricing = Some(ModelPricing {
        input_per_mtok: input.to_string(),
        output_per_mtok: output.to_string(),
        unit: None,
    });
    model
}

fn per_unit(mut model: ModelInfo, usd: &str, unit: &str) -> ModelInfo {
    model.pricing = Some(ModelPricing {
        input_per_mtok: "0".to_string(),
        output_per_mtok: "0".to_string(),
        unit: Some(crate::capability::UnitPrice {
            usd: usd.to_string(),
            unit: unit.to_string(),
            label: "img".to_string(),
        }),
    });
    model
}

fn off(mut model: ModelInfo) -> ModelInfo {
    model.configured = false;
    model
}

fn toolless(mut model: ModelInfo) -> ModelInfo {
    model.supports_tools = false;
    model
}

fn provider(id: &str, auth: ProviderAuth, configured: bool) -> ProviderInfo {
    ProviderInfo {
        id: id.to_string(),
        name: format!("{id} name"),
        auth,
        configured,
    }
}

fn need(stage: &str, reads: &[&str], writes: &[&str], tools: bool) -> StageNeed {
    StageNeed {
        purpose: None,
        stage: stage.to_string(),
        reads: reads.iter().map(|s| s.to_string()).collect(),
        writes: writes.iter().map(|s| s.to_string()).collect(),
        tools,
        clarity: Clarity::Defined,
    }
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// The machine the user tested on: OpenRouter first in the order, Meta
/// last, Google's video models not connected, nothing for 3D.
fn models() -> Vec<ModelInfo> {
    vec![
        model(
            "openrouter",
            "meta/muse-spark-1.3",
            &["text/*", "image/*", "application/pdf"],
            &["text/*"],
        ),
        model(
            "anthropic",
            "claude-opus-5",
            &["text/*", "image/*"],
            &["text/*"],
        ),
        model(
            META,
            MUSE_SPARK,
            &["text/*", "image/*", "video/*", "audio/*", "application/pdf"],
            &["text/*"],
        ),
        toolless(priced(
            model(META, "muse-image-1.0", &["text/*", "image/*"], &["image/*"]),
            "0.01",
            "0",
        )),
        toolless(priced(
            model(
                "openai",
                "gpt-image-2",
                &["text/*", "image/*"],
                &["image/*"],
            ),
            "5",
            "40",
        )),
        off(toolless(priced(
            model(
                "google",
                "veo-3.1-generate-preview",
                &["text/*", "image/*"],
                &["video/*"],
            ),
            "0.4",
            "0",
        ))),
        off(toolless(priced(
            model(
                "google",
                "veo-3.1-lite-generate-preview",
                &["text/*", "image/*"],
                &["video/*"],
            ),
            "0.05",
            "0",
        ))),
    ]
}

fn providers() -> Vec<ProviderInfo> {
    vec![
        provider("openrouter", ProviderAuth::ApiKey, true),
        provider("anthropic", ProviderAuth::ApiKey, true),
        provider("openai", ProviderAuth::ApiKey, true),
        provider("google", ProviderAuth::ApiKey, false),
        provider(META, ProviderAuth::ApiKey, true),
    ]
}

fn order() -> Vec<String> {
    names(&["openrouter", "anthropic", "openai", "google", META])
}

fn pick(provider: &str, model: &str, bare: bool) -> StagePick {
    StagePick::Model {
        route: ModelRoute {
            provider: provider.to_string(),
            model: model.to_string(),
        },
        bare,
    }
}

#[test]
fn every_stage_gets_the_model_the_rules_say() {
    let models = models();
    let providers = providers();
    let order = order();
    let catalog = Catalog {
        models: &models,
        providers: &providers,
        order: &order,
    };
    let google = |ids: &[&str]| StagePick::Connect {
        offer: ProviderOffer {
            provider: provider("google", ProviderAuth::ApiKey, false),
            models: ids
                .iter()
                .filter_map(|id| models.iter().find(|model| model.model == *id))
                .cloned()
                .collect(),
            how: ConnectHow::ApiKey {
                provider: "google".to_string(),
                get_key_url: Some("https://aistudio.google.com/apikey".to_string()),
            },
        },
    };
    let table = [
        // Text stays on Muse Spark, on Meta's own API before OpenRouter's
        // relay, which the order puts first: Meta is pinned.
        (need("plan", &[], &[], true), pick(META, MUSE_SPARK, false)),
        // Meta's Muse reads pictures too.
        (
            need("look", &["image/*"], &[], true),
            pick(META, MUSE_SPARK, false),
        ),
        // Only Meta's own route reads video, so it is pinned: the bare name
        // would land on OpenRouter.
        (
            need("watch", &["video/*"], &[], true),
            pick(META, MUSE_SPARK, false),
        ),
        // Pictures are made by Meta's own image model, before OpenAI's,
        // which comes first in the order; no one earlier in the order
        // serves it, so it is named bare.
        (
            need("render", &["image/*"], &["image/*"], false),
            pick(META, "muse-image-1.0", true),
        ),
        // Video takes Google, which is not connected: the cheaper Veo first.
        (
            need("film", &["image/*"], &["video/*"], false),
            google(&["veo-3.1-lite-generate-preview", "veo-3.1-generate-preview"]),
        ),
        // Nothing makes 3D models.
        (
            need("sculpt", &[], &["model/*"], false),
            StagePick::Unknown {
                mime: "model/*".to_string(),
            },
        ),
    ];
    for (need, expected) in table {
        assert_eq!(
            resolve(&need, &catalog, Scope::Agent),
            expected,
            "{}",
            need.stage
        );
    }
}

#[test]
fn a_connect_offer_lists_its_models_cheapest_first() {
    let models = models();
    let providers = providers();
    let order = order();
    let catalog = Catalog {
        models: &models,
        providers: &providers,
        order: &order,
    };
    let picked = resolve(
        &need("film", &[], &["video/*"], false),
        &catalog,
        Scope::Agent,
    );
    assert_eq!(
        picked.name().as_deref(),
        Some("google/veo-3.1-lite-generate-preview")
    );
    assert_eq!(
        picked.entries(),
        vec![json!({"provider": "google", "model": "veo-3.1-lite-generate-preview"})]
    );
    assert_eq!(picked.route(), None);
}

#[test]
fn the_cheapest_of_equals_wins_and_an_unpriced_one_comes_last() {
    let models = vec![
        off(model("x", "unpriced", &[], &["audio/*"])),
        model("x", "unpriced", &[], &["audio/*"]),
        priced(model("x", "dear", &[], &["audio/*"]), "2", "10"),
        priced(model("x", "cheap", &[], &["audio/*"]), "1", "2"),
        priced(model("x", "nonsense", &[], &["audio/*"]), "free", "2"),
    ];
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &names(&["x"]),
    };
    let picked = resolve(
        &need("speak", &[], &["audio/*"], false),
        &catalog,
        Scope::Agent,
    );
    assert_eq!(picked, pick("x", "cheap", true));
}

#[test]
fn unit_prices_compare_with_unit_prices_of_the_same_unit() {
    let models = vec![
        per_unit(model("x", "dear-image", &[], &["image/*"]), "0.08", "IMAGE"),
        per_unit(
            model("x", "cheap-image", &[], &["image/*"]),
            "0.02",
            "IMAGE",
        ),
        per_unit(model("x", "odd-image", &[], &["image/*"]), "much", "IMAGE"),
        // A token price is on another basis: it is not "cheaper" than an
        // image at $0.02 for reading as 0.5.
        priced(model("x", "token-image", &[], &["image/*"]), "0.25", "0.25"),
    ];
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &names(&["x"]),
    };
    let draw = need("draw", &[], &["image/*"], false);
    assert_eq!(
        resolve(&draw, &catalog, Scope::Agent),
        pick("x", "token-image", true)
    );
    let unit_only = &models[..3];
    let catalog = Catalog {
        models: unit_only,
        ..catalog
    };
    assert_eq!(
        resolve(&draw, &catalog, Scope::Agent),
        pick("x", "cheap-image", true)
    );
}

#[test]
fn a_stage_with_tools_prefers_a_model_that_takes_them() {
    let models = vec![
        toolless(model("a", "fast", &["model/*"], &[])),
        model("b", "slow", &["model/*"], &[]),
    ];
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &names(&["a", "b"]),
    };
    let reads = need("inspect", &["model/*"], &[], true);
    assert_eq!(
        resolve(&reads, &catalog, Scope::Agent),
        pick("b", "slow", true)
    );
    let quiet = StageNeed {
        tools: false,
        ..reads
    };
    assert_eq!(
        resolve(&quiet, &catalog, Scope::Agent),
        pick("a", "fast", true)
    );
}

/// A text model with a context window of `window` tokens, when known.
fn windowed(provider: &str, id: &str, window: Option<u32>) -> ModelInfo {
    ModelInfo {
        context_window: window,
        ..model(provider, id, &["text/*"], &["text/*"])
    }
}

#[test]
fn a_browsing_stage_runs_only_on_a_model_that_takes_tools() {
    let models = vec![
        toolless(model("a", "quick", &["text/*"], &["text/*"])),
        off(model("b", "capable", &["text/*"], &["text/*"])),
    ];
    let providers = [provider("b", ProviderAuth::ApiKey, false)];
    let catalog = Catalog {
        models: &models,
        providers: &providers,
        order: &names(&["a", "b"]),
    };
    let browse = need("explore", &[], &[], true);
    assert!(browse.browses());
    // Nothing set up takes tools, so it is a filter, not a preference: the
    // provider that has one is offered.
    let StagePick::Connect { offer } = resolve(&browse, &catalog, Scope::Agent) else {
        unreachable!("a tool-capable provider is offered");
    };
    assert_eq!(offer.provider.id, "b");
    assert_eq!(offer.models[0].model, "capable");
    // A stage that uses no tools runs on the model set up.
    let quiet = need("write", &[], &[], false);
    assert!(!quiet.browses());
    assert_eq!(
        resolve(&quiet, &catalog, Scope::Agent),
        pick("a", "quick", true)
    );
    // With none that takes tools anywhere, it can't run yet.
    let neither = [toolless(model("a", "quick", &["text/*"], &["text/*"]))];
    let catalog = Catalog {
        models: &neither,
        providers: &[],
        order: &names(&["a"]),
    };
    assert_eq!(
        resolve(&browse, &catalog, Scope::Agent),
        StagePick::Unknown {
            mime: String::new()
        }
    );
}

#[test]
fn a_stage_that_makes_media_is_not_held_to_tools() {
    let models = vec![toolless(model("a", "painter", &["text/*"], &["image/*"]))];
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &names(&["a"]),
    };
    let draw = need("draw", &[], &["image/*"], true);
    assert!(!draw.browses());
    assert_eq!(
        resolve(&draw, &catalog, Scope::Agent),
        pick("a", "painter", true)
    );
}

#[test]
fn a_browsing_stage_needs_at_least_64k_of_context_when_it_is_known() {
    let browse = need("explore", &[], &[], true);
    let order = names(&["small", "big", "unknown"]);
    let models = vec![
        windowed("small", "tiny-1", Some(32_000)),
        windowed("big", "roomy-1", Some(200_000)),
        windowed("unknown", "mystery-1", None),
    ];
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &order,
    };
    assert_eq!(
        resolve(&browse, &catalog, Scope::Agent),
        pick("big", "roomy-1", true)
    );
    // Exactly 64k is enough; an unknown window passes.
    let edge = [
        windowed("small", "tiny-1", Some(32_000)),
        windowed("big", "roomy-1", Some(64_000)),
    ];
    let catalog = Catalog {
        models: &edge,
        providers: &[],
        order: &order,
    };
    assert_eq!(
        resolve(&browse, &catalog, Scope::Agent),
        pick("big", "roomy-1", true)
    );
    let unknown = [
        windowed("small", "tiny-1", Some(32_000)),
        windowed("unknown", "mystery-1", None),
    ];
    let catalog = Catalog {
        models: &unknown,
        providers: &[],
        order: &order,
    };
    assert_eq!(
        resolve(&browse, &catalog, Scope::Agent),
        pick("unknown", "mystery-1", true)
    );
    // A stage that doesn't browse may use the small window.
    let small = [windowed("small", "tiny-1", Some(32_000))];
    let catalog = Catalog {
        models: &small,
        providers: &[],
        order: &order,
    };
    let write = need("write", &[], &[], false);
    assert_eq!(
        resolve(&write, &catalog, Scope::Agent),
        pick("small", "tiny-1", true)
    );
    assert_eq!(
        resolve(&browse, &catalog, Scope::Agent),
        StagePick::Unknown {
            mime: String::new()
        }
    );
}

#[test]
fn muse_spark_browses_whatever_window_leviath_reports_for_it() {
    let models = vec![windowed(META, MUSE_SPARK, Some(8_000))];
    let order = names(&[META]);
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &order,
    };
    let browse = need("explore", &[], &[], true);
    assert_eq!(
        resolve(&browse, &catalog, Scope::InApp),
        pick(META, MUSE_SPARK, true)
    );
    assert!(can_browse(&models[0]));
    // Another model on that small a window can't.
    assert!(!can_browse(&windowed(META, "muse-flash-1.0", Some(8_000))));
}

#[test]
fn a_stage_that_cannot_run_for_want_of_tools_says_so() {
    let browse = need("explore", &[], &[], true);
    let provider = provider("b", ProviderAuth::ApiKey, false);
    let tooled = off(model("b", "capable", &["text/*"], &["text/*"]));
    let toolless = [toolless(model(
        META,
        "muse-flash-1.0",
        &["text/*"],
        &["text/*"],
    ))];
    let offered = [tooled];
    let catalog = Catalog {
        models: &offered,
        providers: std::slice::from_ref(&provider),
        order: &[],
    };
    let connect = resolve(&browse, &catalog, Scope::Agent);
    let said = reason(&browse, &connect);
    assert!(said.contains("no model set up takes tools with room to browse"));
    // A purpose of text is no purpose to connect a provider for.
    let coder = StageNeed {
        purpose: Some("code".to_string()),
        ..browse.clone()
    };
    assert_eq!(reason(&coder, &connect), said);
    // A stage that browses not, and has nothing else to say, says so plainly.
    let quiet = need("write", &[], &[], false);
    assert!(reason(&quiet, &connect).contains("no model set up can."));
    // Nothing anywhere: the type is empty, and the words don't name one.
    let order = names(&[META]);
    let none = Catalog {
        models: &toolless,
        providers: &[],
        order: &order,
    };
    let unknown = resolve(&browse, &none, Scope::Agent);
    assert!(reason(&browse, &unknown).ends_with("takes tools with room to browse."));
    let offload = resolve(&browse, &none, Scope::InApp);
    assert!(reason(&browse, &offload).contains("can't browse with tools here"));
    let mime = StagePick::Offload {
        mime: "video/*".to_string(),
    };
    assert!(reason(&browse, &mime).contains("can't handle video/*"));
    let nothing = StagePick::Unknown {
        mime: "model/obj".to_string(),
    };
    assert!(reason(&browse, &nothing).contains("handles model/obj"));
}

#[test]
fn text_for_code_or_prose_prefers_a_model_made_for_it_and_media_is_unaffected() {
    let models = vec![
        windowed(META, "muse-flash-1.0", None),
        windowed(META, "muse-spark-1.4", None),
    ];
    let order = names(&[META]);
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &order,
    };
    let plain = need("write", &[], &[], false);
    assert_eq!(
        resolve(&plain, &catalog, Scope::Agent)
            .route()
            .unwrap()
            .model,
        "muse-flash-1.0"
    );
    let code = StageNeed {
        purpose: Some("code".to_string()),
        ..plain
    };
    assert_eq!(
        resolve(&code, &catalog, Scope::Agent)
            .route()
            .unwrap()
            .model,
        "muse-spark-1.4"
    );
    // The purpose of text is no purpose for media: it neither marks the
    // writes nor reaches the model's needs.
    assert!(code.content().is_empty());
}

#[test]
fn a_provider_the_order_leaves_out_is_pinned() {
    let models = vec![model(META, MUSE_SPARK, &["text/*"], &["text/*"])];
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &names(&["anthropic"]),
    };
    let picked = resolve(&need("plan", &[], &[], true), &catalog, Scope::Agent);
    assert_eq!(picked, pick(META, MUSE_SPARK, false));
    assert_eq!(picked.name().as_deref(), Some("meta/muse-spark-1.3"));
    assert_eq!(
        picked.entries(),
        vec![
            json!({"provider": "meta", "model": "muse-spark-1.3"}),
            json!({"model": "muse-spark-1.3"})
        ]
    );
    assert_eq!(
        picked.names(),
        names(&["meta/muse-spark-1.3", "muse-spark-1.3"])
    );
}

#[test]
fn polywright_itself_uses_muse_alone() {
    let models = models();
    let providers = providers();
    let order = order();
    let catalog = Catalog {
        models: &models,
        providers: &providers,
        order: &order,
    };
    // Muse reads video in the app, on Meta's own route.
    let watch = need("watch", &["video/*"], &[], true);
    assert_eq!(
        resolve(&watch, &catalog, Scope::InApp),
        pick(META, MUSE_SPARK, false)
    );
    // Making video goes to an agent, never to Google from the app.
    let film = need("film", &[], &["video/*"], false);
    assert_eq!(
        resolve(&film, &catalog, Scope::InApp),
        StagePick::Offload {
            mime: "video/*".to_string()
        }
    );
    // With Meta not set up, the app offers to connect it.
    let unset: Vec<ModelInfo> = models.into_iter().map(off).collect();
    let meta = provider(META, ProviderAuth::ApiKey, false);
    let catalog = Catalog {
        models: &unset,
        providers: std::slice::from_ref(&meta),
        order: &order,
    };
    let offered = resolve(&need("plan", &[], &[], true), &catalog, Scope::InApp);
    let StagePick::Connect { offer } = &offered else {
        unreachable!("{offered:?}")
    };
    assert_eq!(offer.provider, meta);
    assert_eq!(offered.name().as_deref(), Some("meta/muse-spark-1.3"));
}

#[test]
fn a_provider_that_cannot_be_connected_is_not_offered() {
    let models = vec![off(model("local", "mesh", &[], &["model/*"]))];
    let providers = vec![provider("local", ProviderAuth::None, false)];
    let catalog = Catalog {
        models: &models,
        providers: &providers,
        order: &[],
    };
    let sculpt = need("sculpt", &[], &["model/*"], false);
    assert_eq!(
        resolve(&sculpt, &catalog, Scope::Agent),
        StagePick::Unknown {
            mime: "model/*".to_string()
        }
    );
    // An offer whose provider is not listed at all is skipped too.
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &[],
    };
    assert_eq!(
        resolve(&sculpt, &catalog, Scope::Agent),
        StagePick::Unknown {
            mime: "model/*".to_string()
        }
    );
}

#[test]
fn the_unknown_type_is_the_one_nothing_handles_alone() {
    let models = vec![
        model("a", "reader", &["image/*"], &[]),
        model("b", "maker", &[], &["audio/*"]),
    ];
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &[],
    };
    let both = need("mix", &["image/*"], &["audio/*"], false);
    // In the app, where each is handled by some model but none does both,
    // the first need is the one named.
    assert_eq!(
        resolve(&both, &catalog, Scope::InApp),
        StagePick::Offload {
            mime: "image/*".to_string()
        }
    );
    // An agent's stage that makes media runs on the model that makes it,
    // what it reads reaching it as text standing in.
    let maker = resolve(&both, &catalog, Scope::Agent);
    assert_eq!(maker.name().as_deref(), Some("b/maker"));
    assert_eq!(stand_ins(&both, &maker, &catalog), ["image/*"]);
    assert!(
        reason_in(&both, &maker, &catalog)
            .ends_with("It reads image/* as text standing in: no model set up both reads that and makes what it makes."),
    );
    // Of those that make it, the one that reads the most.
    let more = vec![
        model("b", "maker", &[], &["audio/*"]),
        model("c", "reader-maker", &["image/*"], &["audio/*"]),
    ];
    let catalog_more = Catalog {
        models: &more,
        providers: &[],
        order: &[],
    };
    let three = need("mix", &["image/*", "video/*"], &["audio/*"], false);
    let best = resolve(&three, &catalog_more, Scope::Agent);
    assert_eq!(best.name().as_deref(), Some("c/reader-maker"));
    assert_eq!(stand_ins(&three, &best, &catalog_more), ["video/*"]);
    // No stand-ins for a pick that is no model, or one the catalog lost.
    let gone = StagePick::Model {
        route: ModelRoute {
            provider: "z".to_string(),
            model: "gone".to_string(),
        },
        bare: false,
    };
    assert!(stand_ins(&three, &gone, &catalog_more).is_empty());
    let unknown = StagePick::Unknown {
        mime: "x/y".to_string(),
    };
    assert!(stand_ins(&three, &unknown, &catalog_more).is_empty());
    assert_eq!(
        reason_in(&three, &unknown, &catalog_more),
        reason(&three, &unknown)
    );
    let none = need("x", &["image/*", "model/obj"], &[], false);
    assert_eq!(
        resolve(&none, &catalog, Scope::Agent),
        StagePick::Unknown {
            mime: "model/obj".to_string()
        }
    );
    assert_eq!(first_unhandled(&[], &models), "");
}

#[test]
fn picks_name_themselves_and_say_why() {
    let film = need("film", &["image/*"], &["video/*"], false);
    let plan = need("plan", &[], &[], true);
    let spark = pick("openrouter", "meta/muse-spark-1.3", true);
    assert_eq!(spark.name().as_deref(), Some("muse-spark-1.3"));
    assert_eq!(spark.entries(), vec![json!({"model": "muse-spark-1.3"})]);
    assert_eq!(spark.names(), names(&["muse-spark-1.3"]));
    assert_eq!(
        reason(&plan, &spark),
        "plan runs on Meta's Muse Spark, on your provider order: it works in text."
    );
    let meta_spark = pick(META, MUSE_SPARK, false);
    assert_eq!(
        reason(&plan, &meta_spark),
        "plan runs on Meta's Muse Spark, through Meta's own API first and then your provider \
         order if Meta is unavailable: it works in text."
    );
    let image = pick(META, "muse-image-1.0", true);
    assert_eq!(
        reason(&film, &image),
        "film runs on Meta's muse-image-1.0, through Meta's own API first and then your \
         provider order if Meta is unavailable: it reads image/* and makes video/*."
    );
    let offer = ProviderOffer {
        provider: provider("google", ProviderAuth::ApiKey, false),
        models: Vec::new(),
        how: ConnectHow::SignIn {
            provider: "google".to_string(),
        },
    };
    let connect = StagePick::Connect { offer };
    assert_eq!(connect.name(), None);
    assert_eq!(connect.entries(), Vec::<Value>::new());
    assert_eq!(connect.names(), Vec::<String>::new());
    assert_eq!(
        reason(&film, &connect),
        "film needs google name connected: it reads image/* and makes video/*, and no model set \
         up can."
    );
    let offload = StagePick::Offload {
        mime: "video/*".to_string(),
    };
    assert_eq!((offload.name(), offload.entries()), (None, Vec::new()));
    assert_eq!(
        reason(&film, &offload),
        "film goes to an agent: Meta's Muse models can't handle video/*."
    );
    let unknown = StagePick::Unknown {
        mime: "model/*".to_string(),
    };
    assert_eq!((unknown.name(), unknown.entries()), (None, Vec::new()));
    assert_eq!(
        reason(&film, &unknown),
        "film can't run yet: nothing PolyWright knows of handles model/*."
    );
    let reads = need("look", &["image/*"], &[], true);
    assert_eq!(
        reason(&reads, &pick(META, MUSE_SPARK, false)),
        "look runs on Meta's Muse Spark, through Meta's own API first and then your provider \
         order if Meta is unavailable: it reads image/*."
    );
}

#[test]
fn a_need_lists_its_content_reads_first() {
    let film = need("film", &["image/*"], &["video/*"], false);
    assert!(!film.text_only());
    assert!(need("plan", &[], &[], true).text_only());
    assert_eq!(
        film.content(),
        vec![
            ContentNeed {
                purpose: None,
                mime: "image/*".to_string(),
                direction: Direction::Read,
                why: "its film stage reads it".to_string(),
            },
            ContentNeed {
                purpose: None,
                mime: "video/*".to_string(),
                direction: Direction::Write,
                why: "its film stage makes it".to_string(),
            },
        ]
    );
    let back: StageNeed = serde_json::from_value(json!({"stage": "x"})).unwrap();
    assert_eq!(back, need("x", &[], &[], false));
    let text = serde_json::to_value(&film).unwrap();
    assert_eq!(serde_json::from_value::<StageNeed>(text).unwrap(), film);
}

#[test]
fn a_bare_id_is_a_gateway_id_s_last_part() {
    assert_eq!(bare_id("meta/muse-spark-1.3"), "muse-spark-1.3");
    assert_eq!(bare_id("muse-image-1.0"), "muse-image-1.0");
    assert!(is_muse(&model("openrouter", "meta/muse-wonder", &[], &[])));
    assert!(!is_muse(&model(META, "llama-5", &[], &[])));
}

#[test]
fn a_pick_reads_back_from_json() {
    let picked = pick(META, "muse-image-1.0", true);
    let text = serde_json::to_string(&picked).unwrap();
    assert!(text.contains("\"pick\":\"model\""), "{text}");
    assert_eq!(serde_json::from_str::<StagePick>(&text).unwrap(), picked);
    assert_eq!(serde_json::to_value(Scope::InApp).unwrap(), json!("in_app"));
}

/// Muse Spark and Muse Image as a user without Meta set up has them: only
/// through OpenRouter, which the order puts first.
fn without_meta() -> Vec<ModelInfo> {
    vec![
        model(
            "openrouter",
            "meta/muse-spark-1.3",
            &["text/*"],
            &["text/*"],
        ),
        toolless(model(
            "openrouter",
            "meta/muse-image-1.0",
            &["text/*"],
            &["image/*"],
        )),
        off(model(META, MUSE_SPARK, &["text/*"], &["text/*"])),
        model("openai", "gpt-image-2", &["text/*"], &["image/*"]),
    ]
}

#[test]
fn meta_comes_first_for_a_muse_model_and_the_bare_name_follows() {
    let models = models();
    let order = order();
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &order,
    };
    let spark = resolve(&need("plan", &[], &[], true), &catalog, Scope::Agent);
    assert_eq!(
        spark.names(),
        names(&["meta/muse-spark-1.3", "muse-spark-1.3"])
    );
    assert_eq!(
        spark.entries(),
        vec![
            json!({"provider": "meta", "model": "muse-spark-1.3"}),
            json!({"model": "muse-spark-1.3"})
        ]
    );
    let image = resolve(
        &need("render", &["image/*"], &["image/*"], false),
        &catalog,
        Scope::Agent,
    );
    assert_eq!(
        image.names(),
        names(&["meta/muse-image-1.0", "muse-image-1.0"])
    );
}

#[test]
fn without_meta_a_muse_model_keeps_the_bare_name() {
    let models = without_meta();
    let order = order();
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &order,
    };
    let spark = resolve(&need("plan", &[], &[], true), &catalog, Scope::Agent);
    assert_eq!(spark.names(), names(&["muse-spark-1.3"]));
    assert_eq!(spark.entries(), vec![json!({"model": "muse-spark-1.3"})]);
    let image = resolve(
        &need("render", &[], &["image/*"], false),
        &catalog,
        Scope::Agent,
    );
    assert_eq!(image.names(), names(&["muse-image-1.0"]));
}

#[test]
fn a_model_that_is_not_muse_is_named_as_before() {
    let claude = pick("anthropic", "claude-opus-5", true);
    assert_eq!(claude.names(), names(&["claude-opus-5"]));
    let pinned = pick("openai", "gpt-image-2", false);
    assert_eq!(
        pinned.entries(),
        vec![json!({"provider": "openai", "model": "gpt-image-2"})]
    );
    assert_eq!(pinned.names(), names(&["openai/gpt-image-2"]));
}

#[test]
fn pin_meta_puts_meta_in_front_of_a_bare_muse_entry() {
    let models = models();
    let order = order();
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &order,
    };
    let mut graph = json!({"stages": [
        {"name": "a", "model": {"models": [{"model": "muse-spark-1.3"}], "allow_user_default": false}},
        {"name": "b", "model": {"models": [{"model": "muse-image-1.0"}, {"model": "claude-opus-5"}]}},
        {"name": "c", "model": {"models": [{"provider": "meta", "model": "muse-spark-1.3"}, {"model": "muse-spark-1.3"}]}},
        {"name": "d", "model": {"models": [{"provider": "openrouter", "model": "meta/muse-spark-1.3"}]}},
        {"name": "e", "model": {"models": [{"model": "muse-unserved-9"}]}},
        {"name": "f"}
    ]});
    assert!(pin_meta(&mut graph, &catalog));
    let listed = |stage: usize| graph["stages"][stage]["model"]["models"].clone();
    assert_eq!(
        listed(0),
        json!([
            {"provider": "meta", "model": "muse-spark-1.3"},
            {"model": "muse-spark-1.3"}
        ])
    );
    assert_eq!(
        listed(1),
        json!([
            {"provider": "meta", "model": "muse-image-1.0"},
            {"model": "muse-image-1.0"},
            {"model": "claude-opus-5"}
        ])
    );
    assert_eq!(listed(2).as_array().map(Vec::len), Some(2));
    assert_eq!(listed(3).as_array().map(Vec::len), Some(1));
    assert_eq!(listed(4), json!([{"model": "muse-unserved-9"}]));
    // Once pinned, it is left alone.
    assert!(!pin_meta(&mut graph, &catalog));
    // Without Meta, nothing changes.
    let without = without_meta();
    let bare = Catalog {
        models: &without,
        providers: &[],
        order: &order,
    };
    let mut plain =
        json!({"stages": [{"name": "a", "model": {"models": [{"model": "muse-spark-1.3"}]}}]});
    assert!(!pin_meta(&mut plain, &bare));
    assert_eq!(
        plain["stages"][0]["model"]["models"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
}

/// Meta with both Muse text models set up, Wonder with the window Leviath
/// reports for it.
fn both_muses(wonder_window: Option<u32>) -> Vec<ModelInfo> {
    vec![
        windowed(META, MUSE_SPARK, Some(8_000)),
        windowed(META, MUSE_WONDER, wonder_window),
    ]
}

#[test]
fn an_open_stage_runs_on_muse_wonder_and_a_defined_one_on_muse_spark() {
    let models = both_muses(None);
    let order = names(&[META]);
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &order,
    };
    let open = StageNeed {
        clarity: Clarity::Open,
        ..need("investigate", &[], &[], true)
    };
    assert_eq!(
        resolve(&open, &catalog, Scope::Agent),
        pick(META, MUSE_WONDER, true)
    );
    // Defined work, and work open only by its task (settled by the caller),
    // stays on Muse Spark.
    for clarity in [Clarity::Defined, Clarity::ByTask] {
        let stage = StageNeed {
            clarity,
            ..open.clone()
        };
        assert_eq!(
            resolve(&stage, &catalog, Scope::Agent),
            pick(META, MUSE_SPARK, true)
        );
    }
    // Open media work runs on the model that makes it.
    let makes = StageNeed {
        clarity: Clarity::Open,
        ..need("render", &[], &["image/*"], false)
    };
    let painter = [
        models[1].clone(),
        model("a", "painter", &["text/*"], &["image/*"]),
    ];
    let catalog = Catalog {
        models: &painter,
        providers: &[],
        order: &order,
    };
    assert_eq!(
        resolve(&makes, &catalog, Scope::Agent),
        pick("a", "painter", false)
    );
}

#[test]
fn muse_wonder_falls_back_to_muse_spark_when_it_is_not_there_or_cannot_browse() {
    let open = StageNeed {
        clarity: Clarity::Open,
        ..need("investigate", &[], &[], true)
    };
    let order = names(&[META]);
    let unset = vec![
        windowed(META, MUSE_SPARK, None),
        off(windowed(META, MUSE_WONDER, None)),
    ];
    let small = both_muses(Some(32_000));
    let toolless_wonder = vec![
        windowed(META, MUSE_SPARK, None),
        toolless(windowed(META, MUSE_WONDER, None)),
    ];
    let absent = vec![windowed(META, MUSE_SPARK, None)];
    for models in [&unset, &small, &toolless_wonder, &absent] {
        let catalog = Catalog {
            models,
            providers: &[],
            order: &order,
        };
        assert_eq!(
            resolve(&open, &catalog, Scope::Agent),
            pick(META, MUSE_SPARK, true)
        );
    }
    // A gateway alone serves it: used, as the route Leviath finds.
    let gateway = vec![
        windowed(META, MUSE_SPARK, None),
        windowed("openrouter", "meta/muse-wonder-1.0", None),
    ];
    let catalog = Catalog {
        models: &gateway,
        providers: &[],
        order: &order,
    };
    assert_eq!(
        resolve(&open, &catalog, Scope::Agent),
        pick("openrouter", "meta/muse-wonder-1.0", false)
    );
    // Meta and a gateway both serve it: Meta first.
    let both = vec![
        windowed("openrouter", "meta/muse-wonder-1.0", None),
        windowed(META, MUSE_WONDER, None),
    ];
    let catalog = Catalog {
        models: &both,
        providers: &[],
        order: &order,
    };
    assert_eq!(
        resolve(&open, &catalog, Scope::Agent),
        pick(META, MUSE_WONDER, true)
    );
    // Leviath's fallback figure of 128K for a model it has no row for still
    // browses: only a known small window blocks it.
    let fallback = both_muses(Some(128_000));
    let catalog = Catalog {
        models: &fallback,
        providers: &[],
        order: &order,
    };
    assert_eq!(
        resolve(&open, &catalog, Scope::Agent),
        pick(META, MUSE_WONDER, true)
    );
}

#[test]
fn every_spelling_of_a_muse_text_model_is_one_model() {
    for spelling in [
        "muse-wonder",
        "meta/muse-wonder",
        "muse-wonder-1.0",
        "meta/muse-wonder-1.0",
        "Muse-Wonder",
    ] {
        assert_eq!(bare_id(spelling), MUSE_WONDER, "{spelling}");
    }
    for spelling in ["muse-spark", "meta/muse-spark", "muse-spark-1.3"] {
        assert_eq!(bare_id(spelling), MUSE_SPARK, "{spelling}");
    }
    assert_eq!(bare_id("muse-image-1.0"), "muse-image-1.0");
    let wonder = model(META, "muse-wonder", &["text/*"], &["text/*"]);
    assert!(is_muse(&wonder));
    assert_eq!(
        purposes::fitness("meta/muse-wonder", "code"),
        Fitness::Verified
    );
    assert_eq!(
        purposes::fitness("muse-wonder-1.0", "prose"),
        Fitness::Verified
    );
    // A catalog that spells it short still serves the stage, pinned to Meta
    // under its one name.
    let models = vec![wonder];
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &names(&[META]),
    };
    let mut graph = json!({"stages": [
        {"name": "a", "model": {"models": [{"model": "muse-wonder"}]}},
    ]});
    assert!(pin_meta(&mut graph, &catalog));
    assert_eq!(
        graph["stages"][0]["model"]["models"],
        json!([{"provider": META, "model": MUSE_WONDER}, {"model": "muse-wonder"}])
    );
}

#[test]
fn an_open_stage_on_muse_wonder_says_why() {
    let open = StageNeed {
        clarity: Clarity::Open,
        ..need("investigate", &[], &[], true)
    };
    let said = reason(&open, &pick(META, MUSE_WONDER, true));
    assert!(said.starts_with("investigate runs on Meta's Muse Wonder, with Muse Spark behind it"));
    assert!(said.contains("needing investigation and clarity"));
    let json = serde_json::to_value(&open).unwrap();
    assert_eq!(json["clarity"], "open");
    let defined = serde_json::to_value(need("x", &[], &[], false)).unwrap();
    assert_eq!(defined.get("clarity"), None);
}
