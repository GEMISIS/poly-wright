//! Tests for reading the user's answer and saying what a newer agent
//! changes.

use polywright_core::blueprints::StageSummary;
use serde_json::json;

use super::*;

fn stage(name: &str, effort: &str) -> StageSummary {
    StageSummary {
        name: name.to_string(),
        models: vec!["muse-spark-1.3".to_string()],
        effort: Some(effort.to_string()),
        prompts: "p".to_string(),
    }
}

fn shipped(stages: Vec<StageSummary>) -> ShippedBlueprint {
    ShippedBlueprint {
        specialist: "coder".to_string(),
        agent: "Coder".to_string(),
        name: "polywright-coder".to_string(),
        manifest: "m".to_string(),
        digest: "new".to_string(),
        stages,
        graph: json!({"stages": []}),
    }
}

fn installed(version: &str) -> InstalledBlueprint {
    InstalledBlueprint {
        name: "polywright-coder".to_string(),
        digest: "old".to_string(),
        version: version.to_string(),
    }
}

#[test]
fn an_answer_is_read_by_its_word_its_label_or_its_first_word() {
    let choices = blueprints::choices(BlueprintState::Outdated);
    let cases = [
        (TaskAnswer::option("replace"), Some(Choice::Replace)),
        (TaskAnswer::option("keep"), Some(Choice::Keep)),
        (TaskAnswer::option("deny"), Some(Choice::Cancel)),
        (TaskAnswer::option("allow-run"), None),
        (TaskAnswer::Deny { note: None }, Some(Choice::Cancel)),
        (TaskAnswer::Allow { note: None }, Some(Choice::Replace)),
        (
            TaskAnswer::Allow {
                note: Some("  ".to_string()),
            },
            Some(Choice::Replace),
        ),
        (
            TaskAnswer::Allow {
                note: Some("Keep".to_string()),
            },
            Some(Choice::Keep),
        ),
        (
            TaskAnswer::Allow {
                note: Some("maybe later".to_string()),
            },
            None,
        ),
        (
            TaskAnswer::Choose {
                option: "Keep the installed one".to_string(),
            },
            Some(Choice::Keep),
        ),
        (
            TaskAnswer::Choose {
                option: "update".to_string(),
            },
            Some(Choice::Replace),
        ),
    ];
    for (answer, want) in cases {
        assert_eq!(choice(&choices, answer.clone()), want, "{answer:?}");
    }
}

#[test]
fn an_outdated_copy_says_its_version_and_what_its_stages_change() {
    let new = shipped(vec![stage("plan", "high")]);
    let recorded = InstalledAgent {
        digest: "old".to_string(),
        version: "0.3.0".to_string(),
        stages: vec![stage("plan", "low")],
    };
    let lines = changes(
        BlueprintState::Outdated,
        &installed("0.3.1"),
        Some(&recorded),
        &new,
    );
    assert_eq!(
        lines,
        [
            format!("Version 0.3.1 → {VERSION}."),
            "plan: effort low → high.".to_string(),
        ]
    );
    // Leviath gave no version: PolyWright's own record says which.
    let same = InstalledAgent {
        stages: new.stages.clone(),
        ..recorded.clone()
    };
    let lines = changes(BlueprintState::Outdated, &installed(""), Some(&same), &new);
    assert_eq!(
        lines,
        [
            format!("Version 0.3.0 → {VERSION}."),
            "No stage’s models, effort or prompts changed.".to_string(),
        ]
    );
    // With no record of its stages, only the version is said.
    let lines = changes(BlueprintState::Outdated, &installed(""), None, &new);
    assert_eq!(lines, [format!("Version  → {VERSION}.")]);
    // A copy changed outside PolyWright has no list of changes.
    let lines = changes(
        BlueprintState::Modified,
        &installed("9"),
        Some(&recorded),
        &new,
    );
    assert!(lines.is_empty());
}

#[test]
fn a_tracker_names_the_first_step_that_changed_the_graph() {
    let shipped = Arc::new(shipped(Vec::new()));
    let mut tracker = Tracker {
        shipped: Some(Arc::clone(&shipped)),
        why: None,
    };
    tracker.note(&json!({"stages": []}), why::ADJUSTED);
    tracker.note(&json!({"stages": [1]}), why::DESK);
    tracker.note(&json!({"stages": [2]}), why::REVIEWS);
    let planned = tracker.planned().expect("planned");
    assert_eq!(planned.inline, Some(why::DESK));
    let untouched = Tracker {
        shipped: Some(shipped),
        why: None,
    };
    assert_eq!(untouched.planned().expect("planned").inline, None);
    let mut nothing = Tracker {
        shipped: None,
        why: None,
    };
    nothing.note(&json!({}), why::JOB);
    assert!(nothing.planned().is_none());
}

#[test]
fn a_question_polywright_closes_on_is_left_unanswered() {
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    unit.service.close();
    let choice = unit.service.ask_blueprint(
        &TaskId("t1".to_string()),
        &shipped(Vec::new()),
        BlueprintState::Foreign,
        &installed("1"),
        None,
    );
    assert_eq!(choice, Choice::Closing);
}

#[test]
fn the_notice_for_unread_blueprints_names_the_agent() {
    let text = unread_notice("Coder", &BackendError::Unavailable("down".to_string()));
    assert!(text.contains("the Coder task"), "{text}");
    assert!(text.contains("down"), "{text}");
}
