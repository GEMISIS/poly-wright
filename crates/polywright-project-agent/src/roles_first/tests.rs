use polywright_core::capability::roles::{ExpandError, Role, StageRole, expand_noting, table};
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

/// The review list for work by `family`.
fn reviewing(family: &str) -> Vec<String> {
    table()
        .reviewer_list(Some(family))
        .iter()
        .map(|model| model.id.clone())
        .collect()
}

/// `graph` with a role given each listed text stage, then expanded, as a
/// creator's design is: what was said, and the roles.
fn settled(graph: &mut Value, needs: &[StageNeed]) -> (Vec<String>, Vec<StageRole>) {
    let verdict = check(graph, needs, "");
    let (roles, _) = expand_noting(graph).expect("expands");
    (verdict.reasons, roles)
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
    let verdict = check(&mut graph, &needs, "A Godot developer for Hop");
    // Media stages keep what they name; the text stage, on no role's list,
    // is given the defined role, for the expansion to fill.
    assert_eq!(
        verdict.reasons,
        [
            "PolyWright gave the build stage the defined role: it named claude-sonnet-5, gpt-5.4 \
          rather than a role."
        ]
    );
    assert_eq!(graph["stages"][0]["model_role"], "defined");
    assert_eq!(graph["stages"][0]["model"].get("models"), None);
    assert_eq!(models_of(&graph, 1), ["muse-image-1.0", "gpt-image-1-mini"]);
    assert_eq!(models_of(&graph, 3), ["gpt-5.4"]);
    let (_, roles) = settled(&mut graph, &needs);
    assert_eq!(roles, [role("build", Role::Defined, None)]);
    assert_eq!(models_of(&graph, 0), listed(Role::Defined));
}

#[test]
fn the_sprite_artists_two_slips_are_repaired_together() {
    // Live setup run 2026-11-10: a text stage named a model rather than a
    // role, and the review after it named no stage it reviews.
    let mut graph = json!({"stages": [
        stage("draw_plan", &["claude-opus-5.5"]),
        {"name": "verify", "model_role": "review", "model": {}},
    ]});
    let needs = [need("draw_plan", &[]), need("verify", &[])];
    let verdict = check(&mut graph, &needs, "");
    let (roles, inferred) = expand_noting(&mut graph).expect("expands");
    assert_eq!(
        verdict.reasons,
        [
            "PolyWright gave the draw_plan stage the open role: it named claude-opus-5.5 rather \
          than a role."
        ]
    );
    assert_eq!(inferred, [("verify".to_string(), "draw_plan".to_string())]);
    assert_eq!(
        roles,
        [
            role("draw_plan", Role::Open, None),
            role("verify", Role::Review, Some("draw_plan")),
        ]
    );
    assert_eq!(models_of(&graph, 0), listed(Role::Open));
    assert_eq!(models_of(&graph, 1), reviewing("anthropic"));
}

#[test]
fn a_stage_s_name_never_makes_it_a_review() {
    // A stage that fixes what it verifies edits code: it is no judge.
    let mut graph = json!({
        "stages": [
            {"name": "plan", "model_role": "open", "model": {}},
            stage("verify-and-fix", &["gpt-6.1-sol", "claude-opus-5.5"]),
        ],
        "edges": [{"from": "plan", "to": "verify-and-fix"}],
    });
    let needs = [need("plan", &[]), need("verify-and-fix", &[])];
    let (_, roles) = settled(&mut graph, &needs);
    assert_eq!(roles[1], role("verify-and-fix", Role::Defined, None));
    assert_eq!(models_of(&graph, 1), listed(Role::Defined));
}

#[test]
fn a_listed_stage_that_names_what_it_reviews_is_a_review() {
    let mut graph = json!({"stages": [
        stage("plan", &["grok-4.7"]),
        {"name": "check", "reviews": "plan", "model": {"models": [{"model": "gpt-6.1-sol"}]}},
    ]});
    let needs = [need("plan", &[]), need("check", &[])];
    let (reasons, roles) = settled(&mut graph, &needs);
    assert_eq!(
        reasons[1],
        "PolyWright gave the check stage the review role, reviewing the plan stage: it named \
         gpt-6.1-sol rather than a role."
    );
    assert_eq!(
        roles,
        [
            role("plan", Role::Open, None),
            role("check", Role::Review, Some("plan")),
        ]
    );
    // Its partition is of the maker heading the plan's role list, not of
    // the model the plan first listed.
    assert_eq!(models_of(&graph, 0)[0], "claude-opus-5.5");
    assert_eq!(models_of(&graph, 1), reviewing("anthropic"));
    assert_ne!(reviewing("anthropic"), reviewing("xai"));
}

#[test]
fn a_declared_review_partitions_by_its_stage_s_role_list() {
    let mut graph = json!({"stages": [
        stage("plan", &["grok-4.7"]),
        {"name": "check", "model_role": "review", "reviews": "plan", "model": {}},
    ]});
    let needs = [need("plan", &[]), need("check", &[])];
    settled(&mut graph, &needs);
    assert_eq!(models_of(&graph, 1), reviewing("anthropic"));
}

#[test]
fn a_named_review_is_checked_like_any_review() {
    for (reviews, said, error) in [
        (
            json!("check"),
            "reviewing the check stage",
            ExpandError::SelfReview("check".into()),
        ),
        (
            json!(["plan"]),
            "reviewing the [\"plan\"] stage",
            ExpandError::BadReviews {
                stage: "check".into(),
                found: "[\"plan\"]".into(),
            },
        ),
    ] {
        let mut graph = json!({"stages": [
            {"name": "check", "reviews": reviews, "model": {"models": [{"model": "gpt-6.1-sol"}]}},
        ]});
        let verdict = check(&mut graph, &[need("check", &[])], "");
        assert!(verdict.reasons[0].contains(said), "{:?}", verdict.reasons);
        assert_eq!(expand_noting(&mut graph), Err(error));
    }
}

#[test]
fn a_stage_that_carries_a_role_is_left_to_the_expansion() {
    let mut graph = json!({"stages": [
        {"name": "plan", "model_role": "open", "model": {"models": [{"model": "x"}]}},
    ]});
    let before = graph.clone();
    assert_eq!(
        check(&mut graph, &[need("plan", &[])], ""),
        Verdict::default()
    );
    assert_eq!(graph, before);
}

#[test]
fn a_role_list_written_out_is_fine() {
    let open = listed(Role::Open);
    let fast = listed(Role::Fast);
    let mut graph = json!({"stages": [stage("plan", &refs(&open)), stage("tidy", &refs(&fast))]});
    let before = graph.clone();
    let needs = [need("plan", &[]), need("tidy", &[])];
    assert_eq!(check(&mut graph, &needs, ""), Verdict::default());
    assert_eq!(graph, before);
}

#[test]
fn a_reviewer_partition_is_fine() {
    let partition = reviewing("openai");
    assert_ne!(partition, listed(Role::Review));
    let mut graph = json!({"stages": [stage("check", &refs(&partition))]});
    assert_eq!(
        check(&mut graph, &[need("check", &[])], ""),
        Verdict::default()
    );
    // A list in another order is no role list: with no stage named to
    // review, it runs as its first model's role.
    let mut shuffled = partition;
    shuffled.reverse();
    let mut graph = json!({"stages": [stage("check", &refs(&shuffled))]});
    let verdict = check(&mut graph, &[need("check", &[])], "");
    assert_eq!(verdict.reasons.len(), 1);
    assert_ne!(graph["stages"][0]["model_role"], "review");
}

#[test]
fn a_model_the_user_asked_for_is_kept_and_said() {
    let defined = listed(Role::Defined);
    let mut models = vec!["openai/GPT-5.4".to_string()];
    models.extend(defined);
    let mut graph = json!({"stages": [stage("build", &refs(&models))]});
    let asked = "Writes the game's code; use gpt-5.4 for it";
    let verdict = check(&mut graph, &[need("build", &[])], asked);
    assert_eq!(
        verdict.reasons,
        ["PolyWright kept GPT-5.4 on the build stage: you asked for it."]
    );
    // Asked for with a backup of its own, it is the user's list.
    let mut graph = json!({"stages": [stage("build", &["gpt-5.4", "muse-spark-1.3"])]});
    check(&mut graph, &[need("build", &[])], asked);
    assert_eq!(models_of(&graph, 0), ["gpt-5.4", "muse-spark-1.3"]);
}

#[test]
fn a_stage_without_models_is_left_to_its_default() {
    let mut graph = json!({"stages": [{"name": "build", "model": {}}]});
    assert_eq!(
        check(&mut graph, &[need("build", &[])], ""),
        Verdict::default()
    );
}

/// A table whose `delta` is on the review list alone (which `delta` alone
/// is not), and whose chat list is no stage's.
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
decide = ["alpha"]
"#,
    )
    .unwrap()
}

#[test]
fn a_reviewers_model_with_no_stage_named_does_open_work() {
    let mut graph = json!({
        "stages": [
            stage("plan", &["alpha", "beta"]),
            stage("judge", &["delta"]),
            stage("talk", &["gamma", "beta"]),
        ],
        "edges": [{"from": "plan", "to": "judge"}],
    });
    let needs = [need("plan", &[]), need("judge", &[]), need("talk", &[])];
    check_with(&odd_table(), &mut graph, &needs, "");
    // A model only the review list holds never makes a review of its own:
    // only a `reviews` or a declared review does. The chat list is no
    // stage's: its first model is on no stage list.
    assert_eq!(graph["stages"][0].get("model_role"), None);
    assert_eq!(graph["stages"][1]["model_role"], "open");
    assert_eq!(graph["stages"][2]["model_role"], "defined");
}
