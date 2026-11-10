use serde_json::json;

use super::*;

fn graph() -> Value {
    json!({"stages": [
        {"name": "plan", "model_role": "open", "model": {"allow_user_default": false, "effort": "low"}},
        {"name": "check", "model_role": "review", "reviews": "plan",
         "model": {"allow_user_default": false}},
        {"name": "write", "model_role": "defined", "model": {"allow_user_default": false}},
        {"name": "media", "model": {"models": [{"model": "muse-image-1.0"}]}},
        {"name": "late", "model_role": "fast"},
    ]})
}

fn bare(stage: &Value) -> Vec<String> {
    stage["model"]["models"]
        .as_array()
        .expect("models")
        .iter()
        .map(|entry| entry["model"].as_str().expect("bare").to_string())
        .collect()
}

#[test]
fn every_role_stage_gets_its_list_and_loses_its_keys() {
    let mut graph = graph();
    let roles = expand(&mut graph).expect("expands");
    let stages = graph["stages"].as_array().expect("stages");
    assert_eq!(
        stages[0]["model"]["models"],
        json!(table().entries(Role::Open))
    );
    assert_eq!(stages[0]["model"]["effort"], "low");
    assert_eq!(
        stages[2]["model"]["models"],
        json!(table().entries(Role::Defined))
    );
    assert_eq!(
        stages[3]["model"]["models"],
        json!([{"model": "muse-image-1.0"}])
    );
    assert_eq!(
        stages[4]["model"]["models"],
        json!(table().entries(Role::Fast))
    );
    assert!(
        stages
            .iter()
            .all(|s| s.get("model_role").is_none() && s.get("reviews").is_none())
    );
    let names: Vec<&str> = roles.iter().map(|r| r.stage.as_str()).collect();
    assert_eq!(names, ["plan", "check", "write", "late"]);
    assert_eq!(roles[1].reviews.as_deref(), Some("plan"));
    assert_eq!(roles[1].role, Role::Review);
}

#[test]
fn a_review_puts_the_authors_maker_last_whatever_the_stage_order() {
    let mut graph = graph();
    expand(&mut graph).expect("expands");
    let expected: Vec<String> = table()
        .reviewer_list(table().family_of("claude-opus-5.5"))
        .iter()
        .map(|model| model.id.clone())
        .collect();
    assert_eq!(bare(&graph["stages"][1]), expected);
    assert_eq!(
        expected.last().map(String::as_str),
        Some("claude-sonnet-5.5")
    );
    let mut graph = json!({"stages": [
        {"name": "check", "model_role": "review", "reviews": "plan", "model": {}},
        {"name": "plan", "model_role": "open", "model": {}},
    ]});
    expand(&mut graph).expect("expands");
    assert_eq!(bare(&graph["stages"][0]), expected);
}

#[test]
fn a_review_of_a_stage_with_no_models_keeps_the_plain_list() {
    let mut graph = json!({"stages": [
        {"name": "plan"},
        {"name": "check", "model_role": "review", "reviews": "plan", "model": {}},
    ]});
    expand(&mut graph).expect("expands");
    assert_eq!(
        graph["stages"][1]["model"]["models"],
        json!(table().entries(Role::Review))
    );
}

#[test]
fn a_graph_with_no_stages_has_no_roles() {
    assert_eq!(expand(&mut json!({})), Ok(Vec::new()));
}

#[test]
fn naming_a_role_and_models_is_refused() {
    let mut graph = json!({"stages": [
        {"name": "a", "model_role": "open", "model": {"models": [{"model": "x"}]}},
    ]});
    assert_eq!(expand(&mut graph), Err(ExpandError::Both("a".into())));
}

#[test]
fn a_review_the_graph_shows_nothing_for_is_refused_with_the_stages() {
    let mut graph = json!({"stages": [
        {"name": "a", "model_role": "review", "model": {}},
        {"name": "b", "model_role": "open", "model": {}},
    ]});
    let error = expand(&mut graph).expect_err("refused");
    assert_eq!(
        error,
        ExpandError::NoReviewed {
            stage: "a".into(),
            known: "`a`, `b`".into()
        }
    );
    assert!(
        error
            .to_string()
            .contains("the graph's stages are `a`, `b`")
    );
}

fn sounds(edges: Value) -> Value {
    // Live setup run 2026-11-10: Composer and Sound Designer named a review
    // stage with no `reviews`, three times over.
    json!({
        "stages": [
            {"name": "brief", "model_role": "open", "model": {}},
            {"name": "plan", "model_role": "design", "model": {}},
            {"name": "compose", "model": {"models": [{"model": "lyria-3-clip-preview"}]}},
            {"name": "review", "model_role": "review", "model": {}},
        ],
        "edges": edges,
    })
}

#[test]
fn a_review_with_no_reviews_reviews_the_one_stage_leading_into_it() {
    let mut graph = sounds(json!([
        {"from": "brief", "to": "plan"},
        {"from": "plan", "to": "review", "hint": "ready"},
        {"from": "plan", "to": "review", "when": "error"},
        {"from": "compose", "to": "review", "when": "dead_end"},
        {"from": "review", "to": "review"},
        {"from": "ghost", "to": "review"},
    ]));
    let (roles, inferred) = expand_noting(&mut graph).expect("expands");
    assert_eq!(inferred, [("review".to_string(), "plan".to_string())]);
    assert_eq!(roles[2].reviews.as_deref(), Some("plan"));
    assert!(graph["stages"][3]["model"]["models"].is_array());
}

#[test]
fn a_review_led_into_from_two_stages_reviews_a_text_stage_before_it() {
    let edges = json!([
        {"from": "brief", "to": "review"},
        {"from": "plan", "to": "review"},
    ]);
    let mut graph = sounds(edges.clone());
    // The stage before it makes media, so the graph shows nothing.
    let error = expand(&mut graph).expect_err("refused");
    assert!(matches!(error, ExpandError::NoReviewed { .. }), "{error}");
    let mut graph = sounds(edges);
    graph["stages"].as_array_mut().expect("stages").remove(2);
    let (roles, inferred) = expand_noting(&mut graph).expect("expands");
    assert_eq!(inferred, [("review".to_string(), "plan".to_string())]);
    assert_eq!(roles[2].reviews.as_deref(), Some("plan"));
    // A stage before it with no models at all is a text stage too.
    let mut graph = json!({"stages": [
        {"name": "write"},
        {"name": "check", "model_role": "review"},
    ]});
    let (_, inferred) = expand_noting(&mut graph).expect("expands");
    assert_eq!(inferred, [("check".to_string(), "write".to_string())]);
}

#[test]
fn a_stage_that_reviews_the_review_is_not_what_it_reviews() {
    let graph = json!({
        "stages": [
            {"name": "audit", "reviews": "check"},
            {"name": "check"},
        ],
        "edges": [{"from": "audit", "to": "check"}],
    });
    assert_eq!(reviewed_by_graph(&graph, "check", &|_| true), None);
    assert_eq!(reviewed_by_graph(&graph, "ghost", &|_| true), None);
    assert_eq!(reviewed_by_graph(&json!({}), "check", &|_| true), None);
}

#[test]
fn a_review_must_name_a_stage_of_the_graph() {
    let mut graph = json!({"stages": [
        {"name": "a", "model_role": "review", "reviews": "ghost", "model": {}},
    ]});
    assert_eq!(
        expand(&mut graph),
        Err(ExpandError::UnknownReviewed {
            stage: "a".into(),
            reviewed: "ghost".into(),
            known: "`a`".into()
        })
    );
}

#[test]
fn an_unknown_role_word_is_refused_with_the_known_ones() {
    for bad in [json!("wizard"), json!(3)] {
        let mut graph = json!({"stages": [{"name": "a", "model_role": bad, "model": {}}]});
        let text = expand(&mut graph).expect_err("refused").to_string();
        assert!(
            text.contains("defined, open, review, design, vision, fast"),
            "{text}"
        );
    }
}

#[test]
fn the_chat_role_is_refused_for_a_stage() {
    let mut graph = json!({"stages": [{"name": "a", "model_role": "chat", "model": {}}]});
    let text = expand(&mut graph).expect_err("refused").to_string();
    assert!(text.contains("Project Agent"), "{text}");
}

#[test]
fn the_old_role_key_is_refused_so_a_stale_draft_fails_loudly() {
    let mut graph = json!({"stages": [{"name": "a", "role": "open", "model": {}}]});
    let error = expand(&mut graph).expect_err("refused");
    assert_eq!(error, ExpandError::OldRoleKey("a".into()));
    assert!(error.to_string().contains("model_role"));
}

#[test]
fn a_stage_with_no_model_gets_one() {
    let mut graph = json!({"stages": [{"name": "a", "model_role": "fast"}]});
    expand(&mut graph).expect("expands");
    assert_eq!(
        graph["stages"][0]["model"]["models"],
        json!(table().entries(Role::Fast))
    );
    let mut graph = json!({"stages": [{"name": "a", "model_role": "fast", "model": null}]});
    expand(&mut graph).expect("expands");
    assert!(graph["stages"][0]["model"]["models"].is_array());
}

#[test]
fn a_model_that_is_not_an_object_is_refused() {
    let mut graph = json!({"stages": [{"name": "a", "model_role": "fast", "model": "x"}]});
    let error = expand(&mut graph).expect_err("refused");
    assert_eq!(
        error,
        ExpandError::BadModelShape {
            stage: "a".into(),
            found: "\"x\"".into()
        }
    );
    assert!(error.to_string().contains("not an object"));
}

#[test]
fn reviews_must_be_a_stage_name() {
    let mut graph = json!({"stages": [
        {"name": "a", "model_role": "review", "reviews": ["b"], "model": {}},
    ]});
    let error = expand(&mut graph).expect_err("refused");
    assert_eq!(
        error,
        ExpandError::BadReviews {
            stage: "a".into(),
            found: "[\"b\"]".into()
        }
    );
    assert!(error.to_string().contains("[\"b\"]"));
}

#[test]
fn a_review_may_not_review_itself() {
    let mut graph = json!({"stages": [
        {"name": "a", "model_role": "review", "reviews": "a", "model": {}},
    ]});
    let error = expand(&mut graph).expect_err("refused");
    assert_eq!(error, ExpandError::SelfReview("a".into()));
    assert!(error.to_string().contains("itself"));
}

#[test]
fn every_error_names_its_stage() {
    let s = || "s".to_string();
    let errors = [
        ExpandError::Both(s()),
        ExpandError::NoReviewed {
            stage: s(),
            known: "`s`".to_string(),
        },
        ExpandError::OldRoleKey(s()),
        ExpandError::SelfReview(s()),
        ExpandError::UnknownReviewed {
            stage: s(),
            reviewed: "r".to_string(),
            known: "`s`".to_string(),
        },
        ExpandError::BadModelShape {
            stage: s(),
            found: "3".to_string(),
        },
        ExpandError::BadReviews {
            stage: s(),
            found: "3".to_string(),
        },
        ExpandError::ChatRole(s()),
        ExpandError::UnknownRole {
            stage: s(),
            role: "deep".to_string(),
            known: String::new(),
        },
    ];
    for error in errors {
        assert_eq!(error.stage(), "s", "{error}");
    }
}
