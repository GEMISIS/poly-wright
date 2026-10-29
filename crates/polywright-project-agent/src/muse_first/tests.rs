use serde_json::json;

use super::*;

fn model(provider: &str, id: &str, outputs: &[&str], tools: bool) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string(), "image/*".to_string()],
        output_types: outputs.iter().map(|s| s.to_string()).collect(),
        supports_tools: tools,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

/// Live run 9's catalog, in part: Muse's text and picture models, two
/// other vendors' code models, another's picture model and a music model.
fn catalog() -> Vec<ModelInfo> {
    vec![
        model("openrouter", "meta/muse-spark-1.3", &["text/*"], true),
        model("meta", "muse-wonder-1.0", &["text/*"], true),
        model("meta", "muse-image-1.0", &["image/*"], false),
        model("anthropic", "claude-sonnet-5", &["text/*"], true),
        model("openai", "gpt-5.4", &["text/*"], true),
        model("openai", "gpt-image-1-mini", &["image/*"], false),
        model("google", "lyria-3-clip-preview", &["audio/*"], false),
    ]
}

fn need(stage: &str, writes: &[&str]) -> StageNeed {
    StageNeed {
        stage: stage.to_string(),
        writes: writes.iter().map(|s| s.to_string()).collect(),
        tools: writes.is_empty(),
        ..StageNeed::default()
    }
}

fn stage(name: &str, models: &[&str]) -> Value {
    let models: Vec<Value> = models.iter().map(|model| json!({"model": model})).collect();
    json!({"name": name, "model": {"models": models}})
}

#[test]
fn run_9s_godot_developer_and_sprite_artist_are_sent_back_to_muse() {
    // Live run 9: the agent creator saved Godot Developer's code stages on
    // claude-sonnet-5 and gpt-5.4, and Sprite Artist's picture stage on
    // muse-image-1.0 with gpt-image-1-mini behind it.
    let graph = json!({"stages": [
        stage("build", &["claude-sonnet-5", "gpt-5.4"]),
        stage("draw", &["muse-image-1.0", "gpt-image-1-mini"]),
        stage("plan", &["muse-wonder-1.0", "muse-spark-1.3"]),
        stage("compose", &["lyria-3-clip-preview"]),
        stage("unlisted", &["gpt-5.4"]),
    ]});
    let needs = [
        need("build", &[]),
        need("draw", &["image/png"]),
        need("plan", &[]),
        need("compose", &["audio/mpeg"]),
    ];
    let verdict = check(&graph, &needs, (&catalog(), "A Godot developer for Hop"));
    assert_eq!(verdict.problems.len(), 2, "{:?}", verdict.problems);
    assert!(
        verdict.problems[0].starts_with(
            "Stage 'build' names claude-sonnet-5, gpt-5.4: PolyWright's agents run on Meta's \
             Muse models"
        ),
        "{}",
        verdict.problems[0]
    );
    assert!(verdict.problems[0].contains("muse-spark-1.3 for defined work"));
    assert_eq!(
        verdict.problems[1],
        "Stage 'draw' names gpt-image-1-mini: muse-image-1.0 handles its image/png out, and \
         PolyWright's agents run on Meta's Muse models where one fits. Name only Muse models \
         there."
    );
    // No Muse model makes music: the stage keeps its model, and why is said.
    assert_eq!(
        verdict.reasons,
        [
            "PolyWright kept lyria-3-clip-preview on the compose stage: no Muse model handles its \
          audio/mpeg out."
        ]
    );
}

#[test]
fn a_catalog_without_muse_keeps_a_text_stage_s_models_and_says_why() {
    let graph = json!({"stages": [stage("build", &["gpt-5.4"])]});
    let others: Vec<ModelInfo> = catalog().into_iter().filter(|m| !is_muse(m)).collect();
    let verdict = check(&graph, &[need("build", &[])], (&others, ""));
    assert!(verdict.problems.is_empty());
    assert_eq!(
        verdict.reasons,
        ["PolyWright kept gpt-5.4 on the build stage: no Muse model handles its text."]
    );
}

#[test]
fn a_model_the_user_asked_for_is_kept_and_said() {
    let graph = json!({"stages": [stage("build", &["muse-spark-1.3", "openai/GPT-5.4"])]});
    let asked = "Writes the game's code; use gpt-5.4 for it";
    let verdict = check(&graph, &[need("build", &[])], (&catalog(), asked));
    assert!(verdict.problems.is_empty(), "{:?}", verdict.problems);
    assert_eq!(
        verdict.reasons,
        ["PolyWright kept GPT-5.4 on the build stage: you asked for it."]
    );
}

#[test]
fn muse_models_are_named_by_any_spelling_once_each() {
    assert!(is_muse_name("openrouter/meta/muse-spark-1.3"));
    assert!(!is_muse_name("gpt-image-1-mini"));
    let mut models = catalog();
    models.push(model("meta", "muse-spark-1.3", &["text/*"], true));
    let reads = StageNeed {
        reads: vec!["image/png".to_string()],
        ..need("look", &[])
    };
    assert_eq!(
        muse_handles(&reads, &models),
        ["muse-spark-1.3", "muse-wonder-1.0"]
    );
}
