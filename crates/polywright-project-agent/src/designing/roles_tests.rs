//! A draft's stage roles: expanded before it is repaired and checked, kept
//! on the agent, and refused back to the creator when they can't be.

use polywright_core::capability::roles::{Role, table};
use serde_json::json;

use super::*;
use crate::tests::routing::{creating, draft};
use crate::tests::support::*;

/// A change to a draft's stages.
type Change = Box<dyn FnOnce(&mut Value)>;

fn args() -> CreateSpecialistArgs {
    serde_json::from_value(creating(true, Vec::new())).unwrap()
}

/// The mesh checker's draft, its stages changed by `change`.
fn changed(change: impl FnOnce(&mut Value)) -> String {
    let mut design: Value = serde_json::from_str(&draft("mesh-checker", true, &["read_file"]))
        .expect("a draft is JSON");
    change(&mut design["graph"]["stages"]);
    design.to_string()
}

fn role(stage: &str, role: Role, reviews: Option<&str>) -> StageRole {
    StageRole {
        stage: stage.to_string(),
        role,
        reviews: reviews.map(str::to_string),
    }
}

#[test]
fn a_drafts_roles_become_its_models_and_are_kept_on_the_agent() {
    let unit = Rig::new(Vec::new()).unit();
    let answer = draft("mesh-checker", true, &["read_file"]);
    let design = unit
        .service
        .drafted(&args(), None, &answer, By::Creator(""))
        .unwrap_or_else(|_| panic!("the draft is read"));
    assert_eq!(design.issues, Vec::<String>::new());
    let saved = &design.specialist;
    assert_eq!(
        saved.roles,
        [
            role("inspect", Role::Defined, None),
            role("report", Role::Fast, None)
        ]
    );
    let stages = saved.graph["stages"].as_array().expect("stages");
    assert_eq!(
        stages[0]["model"]["models"],
        json!(table().entries(Role::Defined))
    );
    assert_eq!(stages[0].get("model_role"), None);
    // And a dispatch hands them on.
    assert_eq!(crate::specialists::as_definition(saved).roles, saved.roles);
}

#[test]
fn a_review_stage_keeps_the_stage_it_reviews() {
    let unit = Rig::new(Vec::new()).unit();
    let answer = changed(|stages| {
        stages[1]["model_role"] = json!("review");
        stages[1]["reviews"] = json!("inspect");
    });
    let design = unit
        .service
        .drafted(&args(), None, &answer, By::Creator(""))
        .unwrap_or_else(|_| panic!("the draft is read"));
    assert_eq!(
        design.specialist.roles[1],
        role("report", Role::Review, Some("inspect"))
    );
    assert_eq!(design.issues, Vec::<String>::new());
}

#[test]
fn a_review_that_names_no_stage_reviews_the_one_before_it_and_says_so() {
    // Live setup run 2026-11-10: Composer and Sound Designer were dropped
    // for a review stage with no `reviews`.
    let unit = Rig::new(Vec::new()).unit();
    let answer = changed(|stages| stages[1]["model_role"] = json!("review"));
    let design = unit
        .service
        .drafted(&args(), None, &answer, By::Creator(""))
        .unwrap_or_else(|_| panic!("the draft is read"));
    assert_eq!(
        design.specialist.roles[1],
        role("report", Role::Review, Some("inspect"))
    );
    assert_eq!(design.issues, Vec::<String>::new());
    assert!(
        design.specialist.model_reason.ends_with(
            "PolyWright set the report stage to review the inspect stage: the design named none."
        ),
        "{}",
        design.specialist.model_reason
    );
}

#[test]
fn roles_that_cannot_be_expanded_go_back_to_the_creator() {
    let unit = Rig::new(Vec::new()).unit();
    let cases: Vec<(Change, &str)> = vec![
        (
            Box::new(|stages| stages[0]["model"] = json!({"models": [{"model": "gpt-6.1-sol"}]})),
            "stage `inspect` names a role and lists models",
        ),
        (
            Box::new(|stages| stages[0]["model_role"] = json!("review")),
            "review stage `inspect` must name the stage it reviews in `reviews`; the graph's \
             stages are `inspect`, `report`",
        ),
        (
            Box::new(|stages| {
                stages[1]["model_role"] = json!("review");
                stages[1]["reviews"] = json!("gone");
            }),
            "stage `report` reviews `gone`, which is not a stage of the graph",
        ),
        (
            Box::new(|stages| stages[0]["role"] = json!("defined")),
            "stage `inspect` has a `role` key",
        ),
        (
            Box::new(|stages| {
                stages[1]["model_role"] = json!("review");
                stages[1]["reviews"] = json!("report");
            }),
            "review stage `report` reviews itself",
        ),
        (
            Box::new(|stages| stages[0]["model"] = json!("gpt-6.1-sol")),
            "stage `inspect` has a `model` that is \"gpt-6.1-sol\", not an object",
        ),
        (
            Box::new(|stages| {
                stages[1]["model_role"] = json!("review");
                stages[1]["reviews"] = json!(3);
            }),
            "stage `report` has `reviews` 3, not a stage name",
        ),
        (
            Box::new(|stages| stages[0]["model_role"] = json!("deep")),
            "stage `inspect` names the role `deep`",
        ),
    ];
    for (change, said) in cases {
        let answer = changed(change);
        match unit
            .service
            .drafted(&args(), None, &answer, By::Creator(""))
        {
            Err(Unusable::Design(problem)) => {
                assert!(
                    problem.starts_with("The agent creator's design cannot be used: "),
                    "{problem}"
                );
                assert!(problem.contains(said), "{said}: {problem}");
            }
            Err(Unusable::Elsewhere(problem)) => panic!("{said}: elsewhere: {problem}"),
            Ok(design) => panic!("{said}: used, with {:?}", design.issues),
        }
    }
}

#[test]
fn a_users_edit_keeps_the_roles_its_stages_carry() {
    let unit = Rig::new(Vec::new()).unit();
    let mut design: Value = serde_json::from_str(&draft("mesh-checker", true, &["read_file"]))
        .expect("a draft is JSON");
    polywright_core::capability::roles::expand(&mut design["graph"]).expect("expands");
    let kept = [
        role("inspect", Role::Defined, None),
        role("report", Role::Review, Some("inspect")),
        role("gone", Role::Fast, None),
        role("report", Role::Review, Some("gone")),
    ];
    let edited = unit
        .service
        .drafted(&args(), None, &design.to_string(), By::User(&kept))
        .unwrap_or_else(|_| panic!("the edit is read"));
    // A role for a stage no longer there, or reviewing one, is dropped.
    assert_eq!(edited.specialist.roles, kept[..2]);
}

#[test]
fn a_listed_stage_and_a_review_that_names_nothing_are_settled_together() {
    // Live setup run 2026-11-10: Sprite Artist's text stage listed a model,
    // and Composer's review named no stage; one design may do both.
    let unit = Rig::new(Vec::new()).unit();
    let answer = changed(|stages| {
        stages[0].as_object_mut().unwrap().remove("model_role");
        stages[0]["model"] = json!({"models": [{"model": "claude-opus-5.5"}]});
        stages[1]["model_role"] = json!("review");
    });
    let design = unit
        .service
        .drafted(&args(), None, &answer, By::Creator(""))
        .map(Design::by_creator)
        .unwrap_or_else(|_| panic!("the draft is read"));
    assert_eq!(design.issues, Vec::<String>::new());
    assert_eq!(
        design.specialist.roles,
        [
            role("inspect", Role::Open, None),
            role("report", Role::Review, Some("inspect"))
        ]
    );
    let reason = &design.specialist.model_reason;
    assert!(
        reason.contains(
            "PolyWright set the report stage to review the inspect stage: the design named none."
        ),
        "{reason}"
    );
    assert!(
        reason.ends_with(
            "PolyWright gave the inspect stage the open role: it named claude-opus-5.5 rather \
             than a role."
        ),
        "{reason}"
    );
}

#[test]
fn roles_name_the_stages_the_repairs_leave() {
    // The review is no output stage, so the repairs add a report after it,
    // which judges the review; every role names a stage that is there.
    let unit = Rig::new(Vec::new()).unit();
    let answer = changed(|stages| {
        let review = stages[1].as_object_mut().unwrap();
        for key in ["mode", "allow_complete", "require_output"] {
            review.remove(key);
        }
        review.insert("model_role".into(), json!("review"));
        review.insert("tools".into(), json!(["read_file"]));
    });
    let design = unit
        .service
        .drafted(&args(), None, &answer, By::Creator(""))
        .unwrap_or_else(|_| panic!("the draft is read"));
    assert_eq!(
        design.specialist.roles,
        [
            role("inspect", Role::Defined, None),
            role("report", Role::Review, Some("inspect")),
            role("final_report", Role::Review, Some("report")),
        ]
    );
    assert!(
        design
            .specialist
            .model_reason
            .contains("PolyWright set the report stage to review the inspect stage"),
        "{}",
        design.specialist.model_reason
    );
}

#[test]
fn a_reason_gains_each_sentence_with_single_spaces() {
    let mut reason = "  Picked for code. ".to_string();
    append_reason(&mut reason, "Then this.");
    assert_eq!(reason, "Picked for code. Then this.");
    let mut empty = String::new();
    append_reason(&mut empty, "Only this.");
    assert_eq!(empty, "Only this.");
}
