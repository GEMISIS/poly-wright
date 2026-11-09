use serde_json::json;

use super::*;

fn graph() -> Value {
    json!({"stages": [
        {"name": "plan", "role": "open", "model": {"allow_user_default": false, "effort": "low"}},
        {"name": "check", "role": "review", "reviews": "plan",
         "model": {"allow_user_default": false}},
        {"name": "write", "role": "defined", "model": {"allow_user_default": false}},
        {"name": "media", "model": {"models": [{"model": "muse-image-1.0"}]}},
        {"name": "late", "role": "fast"},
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
            .all(|s| s.get("role").is_none() && s.get("reviews").is_none())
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
    assert_eq!(expected.last().map(String::as_str), Some("claude-opus-5.5"));
    let mut graph = json!({"stages": [
        {"name": "check", "role": "review", "reviews": "plan", "model": {}},
        {"name": "plan", "role": "open", "model": {}},
    ]});
    expand(&mut graph).expect("expands");
    assert_eq!(bare(&graph["stages"][0]), expected);
}

#[test]
fn a_review_of_a_stage_with_no_models_keeps_the_plain_list() {
    let mut graph = json!({"stages": [
        {"name": "plan"},
        {"name": "check", "role": "review", "reviews": "plan", "model": {}},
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
        {"name": "a", "role": "open", "model": {"models": [{"model": "x"}]}},
    ]});
    assert_eq!(expand(&mut graph), Err(ExpandError::Both("a".into())));
}

#[test]
fn a_review_must_name_what_it_reviews() {
    let mut graph = json!({"stages": [{"name": "a", "role": "review", "model": {}}]});
    let error = expand(&mut graph).expect_err("refused");
    assert_eq!(error, ExpandError::NoReviewed("a".into()));
    assert!(error.to_string().contains("`a`"));
}

#[test]
fn a_review_must_name_a_stage_of_the_graph() {
    let mut graph = json!({"stages": [
        {"name": "a", "role": "review", "reviews": "ghost", "model": {}},
    ]});
    assert_eq!(
        expand(&mut graph),
        Err(ExpandError::UnknownReviewed {
            stage: "a".into(),
            reviewed: "ghost".into()
        })
    );
}

#[test]
fn an_unknown_role_word_is_refused_with_the_known_ones() {
    for bad in [json!("wizard"), json!(3)] {
        let mut graph = json!({"stages": [{"name": "a", "role": bad, "model": {}}]});
        let text = expand(&mut graph).expect_err("refused").to_string();
        assert!(
            text.contains("defined, open, review, design, vision, fast"),
            "{text}"
        );
    }
}
