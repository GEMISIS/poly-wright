use polywright_core::capability::roles::{Role, expand, table};
use serde_json::json;

use super::*;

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

fn listed(role: Role) -> Vec<String> {
    table().names(role)
}

fn refs(names: &[String]) -> Vec<&str> {
    names.iter().map(String::as_str).collect()
}

#[test]
fn run_9s_godot_developer_is_sent_back_to_the_role_lists() {
    // Live run 9: the agent creator saved Godot Developer's code stages on
    // claude-sonnet-5 and gpt-5.4, and Sprite Artist's picture stage on
    // muse-image-1.0 with gpt-image-1-mini behind it.
    let graph = json!({"stages": [
        stage("build", &["claude-sonnet-5", "gpt-5.4"]),
        stage("draw", &["muse-image-1.0", "gpt-image-1-mini"]),
        stage("compose", &["lyria-3-clip-preview"]),
        stage("unlisted", &["gpt-5.4"]),
    ]});
    let needs = [
        need("build", &[]),
        need("draw", &["image/png"]),
        need("compose", &["audio/mpeg"]),
    ];
    let verdict = check(&graph, &needs, &[], "A Godot developer for Hop");
    // Media stages keep what they name; only the text stage is sent back.
    assert_eq!(
        verdict.problems,
        [
            "Text stages carry a `model_role` (defined/open/review/design/vision/fast) or name \
          exactly one of the role lists; build names claude-sonnet-5, gpt-5.4."
        ]
    );
    assert!(verdict.reasons.is_empty());
}

#[test]
fn a_stage_that_carried_a_role_is_fine() {
    let mut graph = json!({"stages": [
        {"name": "plan", "model_role": "open"},
        {"name": "check", "model_role": "review", "reviews": "plan"},
    ]});
    let roles = expand(&mut graph).expect("expands");
    let needs = [need("plan", &[]), need("check", &[])];
    assert_eq!(check(&graph, &needs, &roles, ""), Verdict::default());
}

#[test]
fn a_role_list_written_out_is_fine() {
    let open = listed(Role::Open);
    let fast = listed(Role::Fast);
    let graph = json!({"stages": [stage("plan", &refs(&open)), stage("tidy", &refs(&fast))]});
    let needs = [need("plan", &[]), need("tidy", &[])];
    assert_eq!(check(&graph, &needs, &[], ""), Verdict::default());
}

#[test]
fn a_reviewer_partition_is_fine() {
    let partition: Vec<String> = table()
        .reviewer_list(Some("openai"))
        .iter()
        .map(|model| model.id.clone())
        .collect();
    assert_ne!(partition, listed(Role::Review));
    let graph = json!({"stages": [stage("check", &refs(&partition))]});
    assert_eq!(
        check(&graph, &[need("check", &[])], &[], ""),
        Verdict::default()
    );
    // A list in another order is no role list.
    let mut shuffled = partition;
    shuffled.reverse();
    let graph = json!({"stages": [stage("check", &refs(&shuffled))]});
    assert_eq!(
        check(&graph, &[need("check", &[])], &[], "").problems.len(),
        1
    );
}

#[test]
fn a_model_the_user_asked_for_is_kept_and_said() {
    let defined = listed(Role::Defined);
    let mut models = vec!["openai/GPT-5.4".to_string()];
    models.extend(defined);
    let graph = json!({"stages": [stage("build", &refs(&models))]});
    let asked = "Writes the game's code; use gpt-5.4 for it";
    let verdict = check(&graph, &[need("build", &[])], &[], asked);
    assert!(verdict.problems.is_empty(), "{:?}", verdict.problems);
    assert_eq!(
        verdict.reasons,
        ["PolyWright kept GPT-5.4 on the build stage: you asked for it."]
    );
    // Asked for with a backup of its own, it is the user's list.
    let graph = json!({"stages": [stage("build", &["gpt-5.4", "muse-spark-1.3"])]});
    let verdict = check(&graph, &[need("build", &[])], &[], asked);
    assert!(verdict.problems.is_empty());
}

#[test]
fn a_stage_without_models_is_left_to_its_default() {
    let graph = json!({"stages": [{"name": "build", "model": {}}]});
    assert_eq!(
        check(&graph, &[need("build", &[])], &[], ""),
        Verdict::default()
    );
}

#[test]
fn a_stage_naming_the_chat_list_is_told_it_is_the_project_agent_s() {
    let table = polywright_core::capability::roles::Roles::parse(
        r#"alias = []

[[model]]
id = "alpha"
family = "anthropic"
reach = ["openrouter"]
notes = "a"

[[model]]
id = "beta"
family = "openai"
reach = ["openrouter"]
notes = "b"

[[model]]
id = "gamma"
family = "google"
reach = ["openrouter"]
notes = "c"

[roles]
defined = ["alpha"]
open = ["alpha", "beta"]
review = ["alpha"]
design = ["alpha"]
vision = ["alpha"]
fast = ["alpha"]
chat = ["gamma", "beta"]
"#,
    )
    .unwrap();
    let graph = json!({"stages": [
        stage("talk", &["gamma", "beta"]),
        stage("plan", &["alpha", "beta"]),
    ]});
    let needs = [need("talk", &[]), need("plan", &[])];
    let verdict = check_with(&table, &graph, &needs, &[], "");
    assert_eq!(verdict.problems.len(), 1, "{:?}", verdict.problems);
    assert!(
        verdict.problems[0].contains("chat list, which is for the Project Agent's own"),
        "{:?}",
        verdict.problems
    );
}
