use polywright_core::capability::{ProviderAuth, ProviderInfo};

use super::*;

/// The Campaign Video Maker's graph, as the agent creator saved it in a
/// marketing project: its generate stage names `sora-2`, then `sora-2-pro`.
fn campaign_graph() -> Value {
    serde_json::from_str(include_str!(
        "../tests/fixtures/campaign_video_maker_graph.json"
    ))
    .unwrap()
}

fn model(provider: &str, id: &str, outputs: &[&str], configured: bool) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string(), "image/*".to_string()],
        output_types: outputs.iter().map(|s| s.to_string()).collect(),
        supports_tools: false,
        context_window: None,
        configured,
        pricing: None,
    }
}

fn provider(id: &str, configured: bool) -> ProviderInfo {
    ProviderInfo {
        id: id.to_string(),
        name: id.to_string(),
        auth: ProviderAuth::ApiKey,
        configured,
    }
}

/// The user's catalog: Sora on OpenAI, three Grok video makers, Veo on a
/// Google not connected, and a chat model.
fn models() -> Vec<ModelInfo> {
    vec![
        model("meta", "muse-spark-1.3", &["text/*"], true),
        model("openai", "sora-2-pro", &["video/*"], true),
        model("openai", "sora-2", &["video/*"], true),
        model("grok", "grok-imagine-video-1.5-lite", &["video/*"], true),
        model("grok", "grok-imagine-video-1.5", &["video/*"], true),
        model("grok", "grok-imagine-video", &["video/*"], true),
        model("google", "veo-3", &["video/*"], false),
    ]
}

fn providers() -> Vec<ProviderInfo> {
    vec![
        provider("meta", true),
        provider("openai", true),
        provider("grok", true),
        provider("google", false),
    ]
}

fn order() -> Vec<String> {
    ["meta", "openai", "grok", "google"]
        .map(String::from)
        .to_vec()
}

fn generate() -> StageNeed {
    StageNeed {
        stage: "generate".to_string(),
        reads: vec!["image/*".to_string()],
        writes: vec!["video/*".to_string()],
        purpose: Some("video".to_string()),
        ..StageNeed::default()
    }
}

fn names(graph: &Value, stage: usize) -> Vec<String> {
    graph["stages"][stage]["model"]["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["model"].as_str().unwrap().to_string())
        .collect()
}

fn fallbacks_of(
    graph: &mut Value,
    models: &[ModelInfo],
    unfit: &UnfitMarks,
) -> Vec<(String, Vec<String>)> {
    let (providers, order) = (providers(), order());
    let catalog = Catalog {
        models,
        providers: &providers,
        order: &order,
    };
    media_fallbacks(
        graph,
        &[generate()],
        &catalog,
        unfit,
        &MimeRegistry::builtin(),
    )
}

#[test]
fn the_campaign_video_makers_sora_only_stage_gets_the_grok_video_makers_after_its_own() {
    let mut graph = campaign_graph();
    assert_eq!(names(&graph, 1), ["sora-2", "sora-2-pro"]);
    let added = fallbacks_of(&mut graph, &models(), &UnfitMarks::default());
    let grok = [
        "grok-imagine-video-1.5-lite",
        "grok-imagine-video-1.5",
        "grok-imagine-video",
    ];
    assert_eq!(
        added,
        vec![("generate".to_string(), grok.map(String::from).to_vec())]
    );
    // The creator's choices stay first, in order; the brief stage is untouched.
    let mut want = vec!["sora-2".to_string(), "sora-2-pro".to_string()];
    want.extend(grok.map(String::from));
    assert_eq!(names(&graph, 1), want);
    assert_eq!(names(&graph, 0), ["muse-spark-1.3"]);
    // Its other settings are kept.
    assert_eq!(graph["stages"][1]["model"]["request_timeout_secs"], 900);
    // Run again, nothing more is added: the stage spans two providers now.
    assert!(fallbacks_of(&mut graph, &models(), &UnfitMarks::default()).is_empty());
}

#[test]
fn a_stage_on_a_muse_model_gets_other_vendors_like_any_other() {
    // A media stage on Meta's model alone has nowhere to go when Meta stops
    // serving it, as one on any other maker's: it gets fallbacks too.
    let mut graph = campaign_graph();
    graph["stages"][1]["model"]["models"] = json!([{"model": "muse-video-1.0"}]);
    let mut catalog = models();
    catalog.push(model("meta", "muse-video-1.0", &["video/*"], true));
    assert!(!fallbacks_of(&mut graph, &catalog, &UnfitMarks::default()).is_empty());
    assert_eq!(names(&graph, 1)[0], "muse-video-1.0");
    assert!(names(&graph, 1).len() > 1);
}

#[test]
fn fallbacks_are_capped_and_skip_unfit_unconnected_and_already_named_models() {
    let mut graph = campaign_graph();
    graph["stages"][1]["model"]["models"] = json!([{"model": "sora-2"}]);
    let mut catalog = models();
    catalog.push(model("acme", "clipgen-1", &["video/mp4"], true));
    catalog.push(model("openrouter", "openai/sora-2", &["video/*"], true));
    let mut unfit = UnfitMarks::default();
    unfit.mark_unfit("grok-imagine-video-1.5-lite", "video", "it failed");
    let added = fallbacks_of(&mut graph, &catalog, &unfit);
    // Sora through a gateway is still OpenAI's: no fallback, and no reason
    // to think the stage spans two makers. Veo isn't connected.
    assert_eq!(
        added[0].1,
        ["grok-imagine-video-1.5", "grok-imagine-video", "clipgen-1"]
    );
    assert_eq!(added[0].1.len(), MAX_FALLBACKS);
}

#[test]
fn a_stage_spanning_two_providers_naming_none_or_making_no_media_is_left_alone() {
    let mut graph = campaign_graph();
    graph["stages"][1]["model"]["models"] =
        json!([{"model": "sora-2"}, {"model": "grok-imagine-video"}]);
    let before = graph.clone();
    assert!(fallbacks_of(&mut graph, &models(), &UnfitMarks::default()).is_empty());
    assert_eq!(graph, before);
    graph["stages"][1]["model"] = json!({});
    assert!(fallbacks_of(&mut graph, &models(), &UnfitMarks::default()).is_empty());
    // A stage without a purpose, or one the graph lacks, gets nothing.
    let mut graph = campaign_graph();
    let (providers, order) = (providers(), order());
    let all = models();
    let catalog = Catalog {
        models: &all,
        providers: &providers,
        order: &order,
    };
    let mut aimless = generate();
    aimless.purpose = None;
    let mut missing = generate();
    missing.stage = "render".to_string();
    let registry = MimeRegistry::builtin();
    let unfit = UnfitMarks::default();
    let needs = [aimless, missing];
    assert!(media_fallbacks(&mut graph, &needs, &catalog, &unfit, &registry).is_empty());
    // Nor does a graph with no stages at all.
    let mut bare = json!({});
    assert!(media_fallbacks(&mut bare, &[generate()], &catalog, &unfit, &registry).is_empty());
    // A text type takes no model, so nothing is found for it.
    let mut text = generate();
    text.writes = vec!["text/markdown".to_string()];
    assert!(media_fallbacks(&mut graph, &[text], &catalog, &unfit, &registry).is_empty());
    // Nothing else makes video: nothing to add.
    let only_sora: Vec<ModelInfo> = models()
        .into_iter()
        .filter(|model| model.provider != "grok")
        .collect();
    assert!(fallbacks_of(&mut graph, &only_sora, &UnfitMarks::default()).is_empty());
}

#[test]
fn a_run_drops_the_models_marked_unfit_while_the_stage_keeps_another() {
    let mut graph = campaign_graph();
    fallbacks_of(&mut graph, &models(), &UnfitMarks::default());
    let mut unfit = UnfitMarks::default();
    unfit.mark_unfit("sora-2", "video", "OpenAI no longer serves it");
    unfit.mark_unfit("sora-2-pro", "video", "OpenAI no longer serves it");
    let dropped = dropped_unfit(&mut graph, &[generate()], &unfit);
    assert_eq!(
        dropped,
        vec![(
            "generate".to_string(),
            vec!["sora-2".to_string(), "sora-2-pro".to_string()]
        )]
    );
    assert_eq!(names(&graph, 1)[0], "grok-imagine-video-1.5-lite");
    // A stage every model of which is marked keeps them: what it waits for
    // is the dispatch's to say.
    let mut graph = campaign_graph();
    assert!(dropped_unfit(&mut graph, &[generate()], &unfit).is_empty());
    assert_eq!(names(&graph, 1), ["sora-2", "sora-2-pro"]);
    // No purpose, no stage or no list: nothing to drop.
    let mut aimless = generate();
    aimless.purpose = None;
    let mut missing = generate();
    missing.stage = "render".to_string();
    assert!(dropped_unfit(&mut graph, &[aimless, missing], &unfit).is_empty());
}
