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
        stage: stage.to_string(),
        reads: reads.iter().map(|s| s.to_string()).collect(),
        writes: writes.iter().map(|s| s.to_string()).collect(),
        tools,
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
        // Text stays on Muse Spark, on the route the user's order gives it:
        // OpenRouter, so the bare name.
        (
            need("plan", &[], &[], true),
            pick("openrouter", "meta/muse-spark-1.3", true),
        ),
        // OpenRouter's Muse reads pictures too.
        (
            need("look", &["image/*"], &[], true),
            pick("openrouter", "meta/muse-spark-1.3", true),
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
        picked.entry(),
        Some(json!({"provider": "google", "model": "veo-3.1-lite-generate-preview"}))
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
        picked.entry(),
        Some(json!({"provider": "meta", "model": "muse-spark-1.3"}))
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
    assert_eq!(spark.entry(), Some(json!({"model": "muse-spark-1.3"})));
    assert_eq!(
        reason(&plan, &spark),
        "plan runs on Meta's Muse Spark: it works in text."
    );
    let image = pick(META, "muse-image-1.0", true);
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
    assert_eq!(connect.entry(), None);
    assert_eq!(
        reason(&film, &connect),
        "film needs google name connected: it reads image/* and makes video/*, and no model set \
         up can."
    );
    let offload = StagePick::Offload {
        mime: "video/*".to_string(),
    };
    assert_eq!((offload.name(), offload.entry()), (None, None));
    assert_eq!(
        reason(&film, &offload),
        "film goes to an agent: Meta's Muse models can't handle video/*."
    );
    let unknown = StagePick::Unknown {
        mime: "model/*".to_string(),
    };
    assert_eq!((unknown.name(), unknown.entry()), (None, None));
    assert_eq!(
        reason(&film, &unknown),
        "film can't run yet: nothing PolyWright knows of handles model/*."
    );
    let reads = need("look", &["image/*"], &[], true);
    assert_eq!(
        reason(&reads, &pick(META, MUSE_SPARK, false)),
        "look runs on Meta's Muse Spark: it reads image/*."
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
                mime: "image/*".to_string(),
                direction: Direction::Read,
                why: "its film stage reads it".to_string(),
            },
            ContentNeed {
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
