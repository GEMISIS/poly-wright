use super::*;
use crate::capability::{ConnectHow, ModelPricing, ProviderAuth};

/// Meta's provider id in Leviath.
const META: &str = "meta";
/// Meta's text model, last in the defined role's list.
const MUSE_SPARK: &str = "muse-spark-1.3";
/// Meta's deeper text model, last in the open role's list.
const MUSE_WONDER: &str = "muse-wonder-1.0";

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

fn pick(provider: &str, model: &str) -> StagePick {
    StagePick::Model {
        route: ModelRoute {
            provider: provider.to_string(),
            model: model.to_string(),
        },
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
                steps: Vec::new(),
            },
        },
    };
    let table = [
        // Text stays on Muse Spark, on the first provider in the user's
        // order that serves it, named bare.
        (
            need("plan", &[], &[], true),
            pick("openrouter", "meta/muse-spark-1.3"),
        ),
        // Meta's Muse reads pictures too.
        (
            need("look", &["image/*"], &[], true),
            pick("openrouter", "meta/muse-spark-1.3"),
        ),
        // Only Meta's own route reads video: it is chosen, and named bare
        // all the same (Leviath puts the route that reads a stage's inputs
        // first).
        (
            need("watch", &["video/*"], &[], true),
            pick(META, MUSE_SPARK),
        ),
        // No role list names an image model, so the order decides: OpenAI's
        // comes before Meta's.
        (
            need("render", &["image/*"], &["image/*"], false),
            pick("openai", "gpt-image-2"),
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
        Some("veo-3.1-lite-generate-preview")
    );
    assert_eq!(
        picked.entries(),
        vec![json!({"model": "veo-3.1-lite-generate-preview"})]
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
    assert_eq!(picked, pick("x", "cheap"));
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
        pick("x", "token-image")
    );
    let unit_only = &models[..3];
    let catalog = Catalog {
        models: unit_only,
        ..catalog
    };
    assert_eq!(
        resolve(&draw, &catalog, Scope::Agent),
        pick("x", "cheap-image")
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
    assert_eq!(resolve(&reads, &catalog, Scope::Agent), pick("b", "slow"));
    let quiet = StageNeed {
        tools: false,
        ..reads
    };
    assert_eq!(resolve(&quiet, &catalog, Scope::Agent), pick("a", "fast"));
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
    assert_eq!(resolve(&quiet, &catalog, Scope::Agent), pick("a", "quick"));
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
    assert_eq!(resolve(&draw, &catalog, Scope::Agent), pick("a", "painter"));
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
        pick("big", "roomy-1")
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
        pick("big", "roomy-1")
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
        pick("unknown", "mystery-1")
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
        pick("small", "tiny-1")
    );
    assert_eq!(
        resolve(&browse, &catalog, Scope::Agent),
        StagePick::Unknown {
            mime: String::new()
        }
    );
}

#[test]
fn muse_spark_needs_the_browsing_window_like_any_model() {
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
        StagePick::Offload {
            mime: String::new()
        }
    );
    assert!(!can_browse(&models[0]));
    assert!(can_browse(&windowed(
        META,
        MUSE_SPARK,
        Some(crate::capability::BROWSING_CONTEXT)
    )));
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
    assert!(reason(&browse, &offload).contains("no model set up can browse with tools here"));
    let mime = StagePick::Offload {
        mime: "video/*".to_string(),
    };
    assert!(reason(&browse, &mime).contains("no model set up can handle video/* here"));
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
fn a_provider_the_order_leaves_out_is_still_named_bare() {
    let models = vec![model(META, MUSE_SPARK, &["text/*"], &["text/*"])];
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &names(&["anthropic"]),
    };
    let picked = resolve(&need("plan", &[], &[], true), &catalog, Scope::Agent);
    assert_eq!(picked, pick(META, MUSE_SPARK));
    // PolyWright never pins a provider, even one the order leaves out.
    assert_eq!(picked.name().as_deref(), Some("muse-spark-1.3"));
    assert_eq!(picked.names(), names(&["muse-spark-1.3"]));
    assert_eq!(picked.entries(), vec![json!({"model": "muse-spark-1.3"})]);
}

#[test]
fn polywright_itself_sees_every_provider() {
    let models = models();
    let providers = providers();
    let order = order();
    let catalog = Catalog {
        models: &models,
        providers: &providers,
        order: &order,
    };
    // Only Meta's own route reads video in the app.
    let watch = need("watch", &["video/*"], &[], true);
    assert_eq!(
        resolve(&watch, &catalog, Scope::InApp),
        pick(META, MUSE_SPARK)
    );
    // Making pictures in the app runs on any provider's model, as an
    // agent's stage does.
    let draw = need("draw", &[], &["image/*"], false);
    assert_eq!(
        resolve(&draw, &catalog, Scope::InApp),
        resolve(&draw, &catalog, Scope::Agent)
    );
    // Making video offers Google, which nothing set up stands in for.
    let film = need("film", &[], &["video/*"], false);
    let StagePick::Connect { offer } = resolve(&film, &catalog, Scope::InApp) else {
        unreachable!("film should offer a provider")
    };
    assert_eq!(offer.provider.id, "google");
    // What nothing PolyWright knows of makes goes to an agent.
    let sculpt = need("sculpt", &[], &["model/*"], false);
    assert_eq!(
        resolve(&sculpt, &catalog, Scope::InApp),
        StagePick::Offload {
            mime: "model/*".to_string()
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
    assert_eq!(offered.name().as_deref(), Some("muse-spark-1.3"));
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
    assert_eq!(maker.name().as_deref(), Some("maker"));
    assert_eq!(maker.route().unwrap().provider, "b");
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
    assert_eq!(best.name().as_deref(), Some("reader-maker"));
    assert_eq!(best.route().unwrap().provider, "c");
    assert_eq!(stand_ins(&three, &best, &catalog_more), ["video/*"]);
    // No stand-ins for a pick that is no model, or one the catalog lost.
    let gone = StagePick::Model {
        route: ModelRoute {
            provider: "z".to_string(),
            model: "gone".to_string(),
        },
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
    // A stage that only reads runs on the model that reads the most, what
    // it doesn't take reaching it as text standing in.
    let reads = need("x", &["image/*", "model/obj"], &[], false);
    let reader = resolve(&reads, &catalog, Scope::Agent);
    assert_eq!(reader.name().as_deref(), Some("reader"));
    assert_eq!(stand_ins(&reads, &reader, &catalog), ["model/obj"]);
    assert!(reason_in(&reads, &reader, &catalog).ends_with(
        "It reads model/obj as text standing in: no model set up that runs it reads that."
    ),);
    // In the app it still goes to an agent; and with nothing set up that
    // could run it, nothing is known.
    assert_eq!(
        resolve(&reads, &catalog, Scope::InApp),
        StagePick::Offload {
            mime: "model/obj".to_string()
        }
    );
    let browsing = need("x", &["image/*", "model/obj"], &[], true);
    let toolless_models: Vec<ModelInfo> = models.iter().cloned().map(toolless).collect();
    let bare = Catalog {
        models: &toolless_models,
        providers: &[],
        order: &[],
    };
    assert_eq!(
        resolve(&browsing, &bare, Scope::Agent),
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
    let spark = pick("openrouter", "meta/muse-spark-1.3");
    assert_eq!(spark.name().as_deref(), Some("muse-spark-1.3"));
    assert_eq!(spark.entries(), vec![json!({"model": "muse-spark-1.3"})]);
    assert_eq!(spark.names(), names(&["muse-spark-1.3"]));
    assert_eq!(
        reason(&plan, &spark),
        "plan runs on the defined role's models, muse-spark-1.3 first: it works in text."
    );
    let sonnet = pick("openrouter", "anthropic/claude-sonnet-5.5");
    assert_eq!(
        reason(&plan, &sonnet),
        "plan runs on the defined role's models, claude-sonnet-5.5 first: it works in text."
    );
    // A text model in no role list is named as the best set up.
    let other = pick("local", "llama-5");
    assert_eq!(
        reason(&plan, &other),
        "plan runs on llama-5: it works in text, and that is the best model set up that can."
    );
    let image = pick(META, "muse-image-1.0");
    assert_eq!(
        reason(&film, &image),
        "film runs on muse-image-1.0: it reads image/* and makes video/*, and that is the best \
         model set up that can."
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
        "film goes to an agent: no model set up can handle video/* here."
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
        reason(&reads, &pick(META, MUSE_SPARK)),
        "look runs on the defined role's models, muse-spark-1.3 first: it reads image/*."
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
}

#[test]
fn a_pick_reads_back_from_json() {
    let picked = pick(META, "muse-image-1.0");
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
fn a_muse_model_is_always_named_bare_whichever_provider_serves_it() {
    let models = models();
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
        &need("render", &["image/*"], &["image/*"], false),
        &catalog,
        Scope::Agent,
    );
    assert_eq!(image.names(), names(&["gpt-image-2"]));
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
fn a_model_that_is_not_muse_is_named_bare_too() {
    let claude = pick("anthropic", "claude-opus-5");
    assert_eq!(claude.names(), names(&["claude-opus-5"]));
    assert_eq!(claude.entries(), vec![json!({"model": "claude-opus-5"})]);
    // A gateway's id is named by its last part, never with its gateway or
    // vendor before it: Leviath picks the provider.
    let gateway = pick("openrouter", "openai/gpt-audio");
    assert_eq!(gateway.entries(), vec![json!({"model": "gpt-audio"})]);
    assert_eq!(gateway.names(), names(&["gpt-audio"]));
    let none = StagePick::Unknown {
        mime: "x/y".to_string(),
    };
    assert!(none.entries().is_empty());
}

/// Meta with both Muse text models set up, Wonder with the window Leviath
/// reports for it.
fn both_muses(wonder_window: Option<u32>) -> Vec<ModelInfo> {
    vec![
        windowed(META, MUSE_SPARK, None),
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
        pick(META, MUSE_WONDER)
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
            pick(META, MUSE_SPARK)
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
        pick("a", "painter")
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
            pick(META, MUSE_SPARK)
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
        pick("openrouter", "meta/muse-wonder-1.0")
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
        pick(META, MUSE_WONDER)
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
        pick(META, MUSE_WONDER)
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
    assert_eq!(
        purposes::fitness("meta/muse-wonder", "code"),
        Fitness::Verified
    );
    assert_eq!(
        purposes::fitness("muse-wonder-1.0", "prose"),
        Fitness::Verified
    );
    // A catalog that spells it short still serves the stage, named bare
    // under its one name whichever provider serves it.
    let models = vec![wonder];
    let catalog = Catalog {
        models: &models,
        providers: &[],
        order: &names(&[META]),
    };
    let open = StageNeed {
        clarity: Clarity::Open,
        ..need("a", &[], &[], true)
    };
    assert_eq!(
        resolve(&open, &catalog, Scope::Agent).entries(),
        vec![json!({"model": MUSE_WONDER})]
    );
}

#[test]
fn an_open_stage_on_the_open_role_says_why() {
    let open = StageNeed {
        clarity: Clarity::Open,
        ..need("investigate", &[], &[], true)
    };
    let said = reason(&open, &pick(META, MUSE_WONDER));
    assert!(
        said.starts_with("investigate runs on the open role's models, muse-wonder-1.0 first"),
        "{said}"
    );
    assert!(said.contains("needing investigation and clarity"));
    let json = serde_json::to_value(&open).unwrap();
    assert_eq!(json["clarity"], "open");
    let defined = serde_json::to_value(need("x", &[], &[], false)).unwrap();
    assert_eq!(defined.get("clarity"), None);
}

/// A text model `provider` serves under `id`.
fn texter(provider: &str, id: &str) -> ModelInfo {
    model(provider, id, &["text/*", "image/*"], &["text/*"])
}

/// What a defined and an open text stage run on with only `models` set up,
/// in the app and in an agent.
fn text_picks(models: &[ModelInfo], order: &[&str]) -> [(StagePick, StagePick); 2] {
    let order = names(order);
    let catalog = Catalog {
        models,
        providers: &[],
        order: &order,
    };
    let defined = need("build", &[], &[], true);
    let open = StageNeed {
        clarity: Clarity::Open,
        ..need("investigate", &[], &[], true)
    };
    [defined, open].map(|need| {
        (
            resolve(&need, &catalog, Scope::InApp),
            resolve(&need, &catalog, Scope::Agent),
        )
    })
}

#[test]
fn a_text_stage_walks_its_role_list_in_either_scope() {
    // Every provider set up: the head of each role's list, on the route the
    // order puts first, in the app and in an agent alike.
    let models = vec![
        texter(META, MUSE_SPARK),
        texter(META, MUSE_WONDER),
        texter("openrouter", "anthropic/claude-opus-5.5"),
        texter("anthropic", "claude-sonnet-5.5"),
        texter("openrouter", "anthropic/claude-sonnet-5.5"),
        texter("openai", "gpt-6.1-sol"),
    ];
    let [defined, open] = text_picks(&models, &["anthropic", "openrouter", "openai", META]);
    assert_eq!(defined.0, pick("anthropic", "claude-sonnet-5.5"));
    assert_eq!(defined.1, defined.0);
    assert_eq!(open.0, pick("openrouter", "anthropic/claude-opus-5.5"));
    assert_eq!(open.1, open.0);
    // A model of the list that can't run the stage (no tools to browse
    // with) is passed over for the next.
    let mut models = models;
    models.retain(|model| !model.model.contains("claude"));
    models.push(toolless(texter("anthropic", "claude-sonnet-5.5")));
    let [defined, _] = text_picks(&models, &["anthropic", "openai", META]);
    assert_eq!(defined.1, pick("openai", "gpt-6.1-sol"));
}

#[test]
fn text_stages_degrade_with_what_is_connected() {
    // Only OpenRouter: Anthropic's models through it.
    let openrouter = [
        texter("openrouter", "meta/muse-spark-1.3"),
        texter("openrouter", "meta/muse-wonder"),
        texter("openrouter", "openai/gpt-6.1-sol"),
        texter("openrouter", "anthropic/claude-opus-5.5"),
        texter("openrouter", "anthropic/claude-sonnet-5.5"),
    ];
    let [defined, open] = text_picks(&openrouter, &["openrouter"]);
    assert_eq!(defined.1, pick("openrouter", "anthropic/claude-sonnet-5.5"));
    assert_eq!(open.1, pick("openrouter", "anthropic/claude-opus-5.5"));
    // Only an OpenAI subscription: GPT for both.
    let codex = [
        texter("codex", "gpt-6-luna"),
        texter("codex", "gpt-6.1-terra"),
        texter("codex", "gpt-6.1-sol"),
    ];
    let [defined, open] = text_picks(&codex, &["codex"]);
    assert_eq!(defined.1, pick("codex", "gpt-6.1-sol"));
    assert_eq!(open.0, pick("codex", "gpt-6.1-sol"));
    // Only Meta: the last of each list.
    let meta = [texter(META, MUSE_WONDER), texter(META, MUSE_SPARK)];
    let [defined, open] = text_picks(&meta, &[META]);
    assert_eq!(defined.0, pick(META, MUSE_SPARK));
    assert_eq!(open.1, pick(META, MUSE_WONDER));
    // Nothing set up: nothing to run on, and nothing known to connect.
    let [defined, open] = text_picks(&[], &[]);
    assert!(matches!(defined.0, StagePick::Offload { .. }));
    assert!(matches!(open.1, StagePick::Unknown { .. }));
}

#[test]
fn a_text_stage_no_role_model_runs_falls_back_to_what_fits() {
    let models = [texter("local", "llama-5")];
    let [defined, _] = text_picks(&models, &["local"]);
    assert_eq!(defined.1, pick("local", "llama-5"));
}
