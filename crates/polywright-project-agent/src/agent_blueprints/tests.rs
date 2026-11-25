//! Tests for reading the user's answer and saying what a newer agent
//! changes.

use polywright_core::blueprints::StageSummary;
use polywright_core::clock::Timestamp;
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
        graph_digest: "graph".to_string(),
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
    let choices = blueprints::choices(BlueprintState::Outdated, 2);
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
        // A note that names no option is no answer, never a replacement.
        (
            TaskAnswer::Allow {
                note: Some("looks good".to_string()),
            },
            None,
        ),
        (
            TaskAnswer::Allow {
                note: Some("kep".to_string()),
            },
            None,
        ),
        // One that starts with an option's word is that answer.
        (
            TaskAnswer::Allow {
                note: Some("keep, I edited the prompt".to_string()),
            },
            Some(Choice::Keep),
        ),
        (
            TaskAnswer::Allow {
                note: Some("update all 2 agents".to_string()),
            },
            Some(Choice::All),
        ),
        (
            TaskAnswer::Choose {
                option: "Update all 2 agents".to_string(),
            },
            Some(Choice::All),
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
        graph: "graph0".to_string(),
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
fn the_notice_for_unread_blueprints_names_the_agent() {
    let text = unread_notice("Coder", &BackendError::Unavailable("down".to_string()));
    assert!(text.contains("the Coder task"), "{text}");
    assert!(text.contains("down"), "{text}");
}

#[test]
fn a_task_stopped_before_it_could_wait_behind_another_never_waits() {
    use polywright_core::task::{TaskDisposition, TaskRecord};

    let rig = crate::tests::support::Rig::new(Vec::new());
    rig.backend.inner.keep_blueprints();
    let unit = rig.unit();
    let shipped = Arc::new(unit.rig.catalog.shipped("coder", VERSION).expect("ships"));
    let task = TaskId("t1".to_string());
    unit.service.blueprint_sessions.lock().unwrap().insert(
        shipped.name.clone(),
        session::Session {
            owner: TaskId("t0".to_string()),
            asked: None,
            waiters: Vec::new(),
        },
    );
    let record = TaskRecord {
        id: task.clone(),
        conversation: None,
        specialist: "coder".to_string(),
        title: "Code".to_string(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: std::path::PathBuf::new(),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status: polywright_core::TaskStatus::Queued,
        run_id: None,
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    };
    unit.service.state().tasks.insert(
        task.clone(),
        crate::tasks::LiveTask {
            record,
            activity: polywright_core::ActivityId(1),
            caller: None,
            scout: None,
            filing: false,
            interactions: std::collections::BTreeMap::new(),
            doing: Default::default(),
            stopping: true,
            accepts: None,
            blueprint: Some(Planned {
                shipped: Arc::clone(&shipped),
                inline: None,
            }),
            waiting: None,
            resolving: false,
            confirmed: Vec::new(),
            asked: false,
            retry: crate::retired::Retry::Never,
        },
    );
    let request = TaskRequest {
        inputs: Vec::new(),
        task: task.clone(),
        specialist: "coder".to_string(),
        title: "Code".to_string(),
        instructions: String::new(),
        constraints: Vec::new(),
        acceptance: Vec::new(),
        workdir: std::path::PathBuf::new(),
        graph: shipped.graph.clone(),
        context: Vec::new(),
        attachments: Vec::new(),
        metadata: std::collections::BTreeMap::new(),
        unattended: false,
        run_without_asking: false,
        allow: Vec::new(),
        blueprint: None,
    };
    let resolved = unit.service.resolve_blueprint(&task, request);
    assert!(
        matches!(resolved, session::Resolved::Cancelled),
        "{resolved:?}"
    );
    let sessions = unit.service.blueprint_sessions.lock().unwrap();
    assert!(sessions[&shipped.name].waiters.is_empty(), "it never waits");
}
