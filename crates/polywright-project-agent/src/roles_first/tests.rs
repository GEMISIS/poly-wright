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

fn role(stage: &str, role: Role, reviews: Option<&str>) -> StageRole {
    StageRole {
        stage: stage.to_string(),
        role,
        reviews: reviews.map(str::to_string),
    }
}

/// The bare names `graph`'s stage `index` lists.
fn models_of(graph: &Value, index: usize) -> Vec<String> {
    stage_models(graph)[index].models.clone()
}

#[test]
fn run_9s_godot_developer_is_given_the_defined_role() {
    // Live run 9: the agent creator saved Godot Developer's code stages on
    // claude-sonnet-5 and gpt-5.4, and Sprite Artist's picture stage on
    // muse-image-1.0 with gpt-image-1-mini behind it.
    let mut graph = json!({"stages": [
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
    let mut roles = Vec::new();
    let verdict = check(&mut graph, &needs, &mut roles, "A Godot developer for Hop");
    // Media stages keep what they name; the text stage, on no role's list,
    // gets the defined role.
    assert_eq!(
        verdict,
        Verdict {
            problems: Vec::new(),
            reasons: vec![
                "PolyWright gave the build stage the defined role: it named claude-sonnet-5, \
                 gpt-5.4 rather than a role."
                    .to_string()
            ],
        }
    );
    assert_eq!(roles, [role("build", Role::Defined, None)]);
    assert_eq!(models_of(&graph, 0), listed(Role::Defined));
    assert_eq!(models_of(&graph, 1), ["muse-image-1.0", "gpt-image-1-mini"]);
    assert_eq!(models_of(&graph, 3), ["gpt-5.4"]);
    assert_eq!(graph["stages"][0].get("model_role"), None);
}

#[test]
fn the_sprite_artists_listed_models_become_roles() {
    // Live setup run 2026-11-10: Sprite Artist's text stages named models
    // rather than roles, and the agent was dropped for it.
    let mut graph = json!({
        "stages": [
            stage("draw_plan", &["claude-opus-5.5"]),
            stage("verify", &["gpt-6.1-sol", "claude-opus-5.5"]),
            stage("draw", &["muse-image-1.0"]),
            stage("check_sheet", &["openai/gpt-6.1-sol"]),
        ],
        "edges": [
            {"from": "draw_plan", "to": "verify"},
            {"from": "verify", "to": "draw"},
            {"from": "verify", "to": "check_sheet", "when": "error"},
        ],
    });
    let needs = [
        need("draw_plan", &[]),
        need("draw", &["image/png"]),
        need("verify", &[]),
        need("check_sheet", &[]),
    ];
    let mut roles = vec![role("tidy", Role::Fast, None)];
    let verdict = check(&mut graph, &needs, &mut roles, "");
    assert_eq!(verdict.problems, Vec::<String>::new());
    assert_eq!(
        verdict.reasons,
        [
            "PolyWright gave the draw_plan stage the open role: it named claude-opus-5.5 rather \
             than a role.",
            "PolyWright gave the verify stage the review role, reviewing the draw_plan stage: it \
             named gpt-6.1-sol, claude-opus-5.5 rather than a role.",
            // Named like a review, but only an error edge leads into it and
            // the stage before it makes media: its model's own role.
            "PolyWright gave the check_sheet stage the defined role: it named gpt-6.1-sol rather \
             than a role.",
        ]
    );
    assert_eq!(
        roles,
        [
            role("tidy", Role::Fast, None),
            role("draw_plan", Role::Open, None),
            role("verify", Role::Review, Some("draw_plan")),
            role("check_sheet", Role::Defined, None),
        ]
    );
    assert_eq!(models_of(&graph, 0), listed(Role::Open));
    let reviewers: Vec<String> = table()
        .reviewer_list(Some("anthropic"))
        .iter()
        .map(|model| model.id.clone())
        .collect();
    assert_eq!(models_of(&graph, 1), reviewers);
    assert_eq!(graph["stages"][1].get("reviews"), None);
    assert_eq!(models_of(&graph, 2), ["muse-image-1.0"]);
}

#[test]
fn a_stage_that_carried_a_role_is_fine() {
    let mut graph = json!({"stages": [
        {"name": "plan", "model_role": "open"},
        {"name": "check", "model_role": "review", "reviews": "plan"},
    ]});
    let mut roles = expand(&mut graph).expect("expands");
    let kept = roles.clone();
    let needs = [need("plan", &[]), need("check", &[])];
    assert_eq!(
        check(&mut graph, &needs, &mut roles, ""),
        Verdict::default()
    );
    assert_eq!(roles, kept);
}

#[test]
fn a_role_list_written_out_is_fine() {
    let open = listed(Role::Open);
    let fast = listed(Role::Fast);
    let mut graph = json!({"stages": [stage("plan", &refs(&open)), stage("tidy", &refs(&fast))]});
    let needs = [need("plan", &[]), need("tidy", &[])];
    assert_eq!(
        check(&mut graph, &needs, &mut Vec::new(), ""),
        Verdict::default()
    );
}

#[test]
fn a_reviewer_partition_is_fine() {
    let partition: Vec<String> = table()
        .reviewer_list(Some("openai"))
        .iter()
        .map(|model| model.id.clone())
        .collect();
    assert_ne!(partition, listed(Role::Review));
    let mut graph = json!({"stages": [stage("check", &refs(&partition))]});
    assert_eq!(
        check(&mut graph, &[need("check", &[])], &mut Vec::new(), ""),
        Verdict::default()
    );
    // A list in another order is no role list: with no stage to review,
    // it runs as its first model's role.
    let mut shuffled = partition;
    shuffled.reverse();
    let mut graph = json!({"stages": [stage("check", &refs(&shuffled))]});
    let verdict = check(&mut graph, &[need("check", &[])], &mut Vec::new(), "");
    assert_eq!(verdict.problems, Vec::<String>::new());
    assert_eq!(verdict.reasons.len(), 1);
}

#[test]
fn a_model_the_user_asked_for_is_kept_and_said() {
    let defined = listed(Role::Defined);
    let mut models = vec!["openai/GPT-5.4".to_string()];
    models.extend(defined);
    let mut graph = json!({"stages": [stage("build", &refs(&models))]});
    let asked = "Writes the game's code; use gpt-5.4 for it";
    let verdict = check(&mut graph, &[need("build", &[])], &mut Vec::new(), asked);
    assert!(verdict.problems.is_empty(), "{:?}", verdict.problems);
    assert_eq!(
        verdict.reasons,
        ["PolyWright kept GPT-5.4 on the build stage: you asked for it."]
    );
    // Asked for with a backup of its own, it is the user's list.
    let mut graph = json!({"stages": [stage("build", &["gpt-5.4", "muse-spark-1.3"])]});
    let verdict = check(&mut graph, &[need("build", &[])], &mut Vec::new(), asked);
    assert!(verdict.problems.is_empty());
    assert_eq!(models_of(&graph, 0), ["gpt-5.4", "muse-spark-1.3"]);
}

#[test]
fn a_stage_without_models_is_left_to_its_default() {
    let mut graph = json!({"stages": [{"name": "build", "model": {}}]});
    assert_eq!(
        check(&mut graph, &[need("build", &[])], &mut Vec::new(), ""),
        Verdict::default()
    );
}

/// A table whose `delta` is on the review list alone (which `delta` alone is
/// not), and whose chat list
/// is no stage's.
fn odd_table() -> roles::Roles {
    roles::Roles::parse(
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

[[model]]
id = "delta"
family = "google"
reach = ["openrouter"]
notes = "d"

[roles]
defined = ["alpha"]
open = ["alpha", "beta"]
review = ["delta", "alpha"]
design = ["alpha"]
vision = ["alpha"]
fast = ["alpha"]
chat = ["gamma", "beta"]
"#,
    )
    .unwrap()
}

#[test]
fn a_reviewers_model_reviews_where_the_graph_shows_what_and_else_does_defined_work() {
    let mut graph = json!({
        "stages": [
            stage("lone", &["delta"]),
            stage("talk", &["gamma", "beta"]),
            stage("plan", &["alpha", "beta"]),
            stage("judge", &["delta"]),
        ],
        "edges": [{"from": "plan", "to": "judge"}],
    });
    let needs = [
        need("lone", &[]),
        need("talk", &[]),
        need("plan", &[]),
        need("judge", &[]),
    ];
    let mut roles = Vec::new();
    let verdict = check_with(&odd_table(), &mut graph, &needs, &mut roles, "");
    assert_eq!(verdict.problems, Vec::<String>::new());
    // The chat list is no stage's: its first model is on no stage list.
    assert_eq!(
        roles,
        [
            role("lone", Role::Defined, None),
            role("talk", Role::Defined, None),
            role("judge", Role::Review, Some("plan")),
        ]
    );
}

#[test]
fn a_graph_whose_roles_still_fail_says_why() {
    let mut graph = json!({"stages": [
        {"name": "stale", "role": "open"},
        stage("build", &["claude-sonnet-5"]),
    ]});
    let mut roles = Vec::new();
    let verdict = check(&mut graph, &[need("build", &[])], &mut roles, "");
    assert_eq!(
        verdict.problems,
        ["stage `stale` has a `role` key; a stage's model role is `model_role`."]
    );
    assert!(roles.is_empty());
}
