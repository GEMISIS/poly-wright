use polywright_core::capability::{ProviderAuth, ProviderInfo};
use polywright_core::clock::Timestamp;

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

#[test]
fn a_run_drops_the_models_recorded_short_of_the_ask_while_one_set_up_can_run() {
    use polywright_core::capability::limits::{Limits, note_take};
    let mut limits = Limits::new();
    note_take(&mut limits, "sora-2", (20.0, 8.0), Timestamp::now());
    let makers = models();
    let others = ["grok-imagine-video-1.5".to_string()];
    fn with<'a>(
        (makers, others): (&'a [ModelInfo], &'a [String]),
        limits: &'a Limits,
    ) -> (&'a [ModelInfo], &'a Limits, &'a [String]) {
        (makers, limits, others)
    }
    let set = (makers.as_slice(), others.as_slice());
    let mut graph = campaign_graph();
    // Recorded short of 20 s: left out, the next of the list runs.
    let passed = dropped_short(&mut graph, "generate", with(set, &limits), 20.0).unwrap();
    assert_eq!(passed.gone, [("sora-2".to_string(), 8000)]);
    assert_eq!(
        (passed.stage.as_str(), passed.asked_ms),
        ("generate", 20_000)
    );
    assert_eq!(passed.started, "sora-2-pro");
    assert_eq!(names(&graph, 1), ["sora-2-pro"]);
    // An ask it can meet drops nothing.
    let mut graph = campaign_graph();
    assert_eq!(
        dropped_short(&mut graph, "generate", with(set, &limits), 5.0),
        None
    );
    assert_eq!(names(&graph, 1), ["sora-2", "sora-2-pro"]);
    // Every listed model recorded short: the run goes to the others.
    note_take(&mut limits, "sora-2-pro", (20.0, 9.0), Timestamp::now());
    let passed = dropped_short(&mut graph, "generate", with(set, &limits), 20.0).unwrap();
    assert_eq!(passed.started, "grok-imagine-video-1.5");
    assert_eq!(passed.gone.len(), 2);
    assert_eq!(names(&graph, 1), ["grok-imagine-video-1.5"]);
    // With no others to go to, the list is kept.
    let mut graph = campaign_graph();
    let none = (makers.as_slice(), &limits, &[][..]);
    assert_eq!(dropped_short(&mut graph, "generate", none, 20.0), None);
    assert_eq!(names(&graph, 1), ["sora-2", "sora-2-pro"]);
    // No such stage, and a stage with no list of models.
    assert_eq!(
        dropped_short(&mut graph, "render", with(set, &limits), 20.0),
        None
    );
    graph["stages"][1]["model"] = json!({});
    assert_eq!(
        dropped_short(&mut graph, "generate", with(set, &limits), 20.0),
        None
    );
}

#[test]
fn a_run_does_not_leave_out_a_model_for_a_length_it_landed() {
    use polywright_core::capability::limits::{Limits, note_take};
    let mut limits = Limits::new();
    // sora-2 made 20 s as asked, then 30 s of a 40 s ask.
    note_take(&mut limits, "sora-2", (20.0, 19.0), Timestamp::now());
    note_take(&mut limits, "sora-2", (40.0, 30.0), Timestamp::now());
    let makers = models();
    let others = ["grok-imagine-video-1.5".to_string()];
    let mut graph = campaign_graph();
    let set = (makers.as_slice(), &limits, &others[..]);
    assert_eq!(dropped_short(&mut graph, "generate", set, 20.0), None);
    assert_eq!(names(&graph, 1), ["sora-2", "sora-2-pro"]);
    // A length it never landed is still its limit.
    let passed = dropped_short(&mut graph, "generate", set, 40.0).unwrap();
    assert_eq!(passed.gone, [("sora-2".to_string(), 30_000)]);
}

#[test]
fn a_model_set_up_on_two_providers_is_named_once_and_the_places_go_to_distinct_makers() {
    let mut twice = models();
    twice.insert(1, model("grok", "sora-2-pro", &["video/*"], true));
    let (providers, order) = (providers(), order());
    let catalog = Catalog {
        models: &twice,
        providers: &providers,
        order: &order,
    };
    let query = Query {
        mime: "video/*".to_string(),
        direction: Direction::Write,
        purpose: Some("video".to_string()),
        needs_tools: false,
        family: None,
    };
    let all = |_: &str| true;
    let marks = UnfitMarks::default();
    let registry = MimeRegistry::builtin();
    let found = other_makers(&query, (&catalog, &marks, &registry), &all);
    let mut distinct = found.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), found.len(), "{found:?}");
    assert_eq!(found.len(), MAX_FALLBACKS, "{found:?}");
}

#[test]
fn other_makers_are_the_best_set_up_for_the_type_that_can_reach() {
    let (models, providers, order) = (models(), providers(), order());
    let catalog = Catalog {
        models: &models,
        providers: &providers,
        order: &order,
    };
    let registry = MimeRegistry::builtin();
    let unfit = UnfitMarks::default();
    let query = |mime: &str, purpose: Option<&str>| Query {
        mime: mime.to_string(),
        direction: Direction::Write,
        purpose: purpose.map(str::to_string),
        needs_tools: false,
        family: None,
    };
    let all = |_: &str| true;
    let video = query("video/*", Some("video"));
    let found = other_makers(&video, (&catalog, &unfit, &registry), &all);
    assert!(
        found.len() <= MAX_FALLBACKS && !found.is_empty(),
        "{found:?}"
    );
    assert!(!found.contains(&"veo-3".to_string()), "{found:?}");
    // What the caller says cannot reach is left out.
    let no_sora = |name: &str| !name.starts_with("sora");
    let found = other_makers(&video, (&catalog, &unfit, &registry), &no_sora);
    assert!(
        found.iter().all(|name| !name.starts_with("sora")),
        "{found:?}"
    );
    assert!(!found.is_empty());
    // A type any model writes has no models to rank.
    let text = query("text/plain", None);
    assert!(other_makers(&text, (&catalog, &unfit, &registry), &all).is_empty());
}
