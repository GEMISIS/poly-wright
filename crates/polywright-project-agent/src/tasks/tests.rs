//! Task helpers: backend readiness, answers to specialists, outcomes and
//! reports.

use std::path::PathBuf;

use polywright_core::task::{ChangedFile, FileChange};

use super::*;

#[test]
fn only_a_ready_backend_runs_specialists() {
    assert_eq!(
        backend_problem(&BackendStatus::Ready {
            version: "1".to_string()
        }),
        None
    );
    let missing = backend_problem(&BackendStatus::NotInstalled {
        hint: "brew install lev".to_string(),
    });
    assert!(
        missing
            .unwrap()
            .contains("is not installed: brew install lev.")
    );
    let attention = backend_problem(&BackendStatus::NeedsAttention {
        problem: "an older daemon is running".to_string(),
        remedy: "Restart it with lev daemon restart.".to_string(),
    });
    assert_eq!(
        attention.unwrap(),
        "Leviath needs attention before it can run specialists: an older daemon is running. \
         Restart it with lev daemon restart."
    );
    assert!(
        backend_problem(&BackendStatus::Unknown)
            .unwrap()
            .contains("has not been checked")
    );
}

fn interaction(kind: InteractionKind, options: &[&str]) -> Interaction {
    Interaction {
        id: "i".to_string(),
        kind,
        prompt: "?".to_string(),
        options: options.iter().map(|o| o.to_string()).collect(),
        tool: None,
    }
}

#[test]
fn answers_fit_what_the_specialist_asked() {
    let note = || Some("because".to_string());
    assert_eq!(
        interaction_answer(None, false, note()),
        InteractionAnswer::Deny { feedback: note() }
    );
    assert_eq!(
        interaction_answer(None, true, None),
        InteractionAnswer::Approve
    );
    let approval = interaction(InteractionKind::ToolApproval, &[]);
    assert_eq!(
        interaction_answer(Some(&approval), true, None),
        InteractionAnswer::Approve
    );
    let choice = interaction(InteractionKind::Choice, &["first", "second"]);
    assert_eq!(
        interaction_answer(Some(&choice), true, None),
        InteractionAnswer::Choice("first".to_string())
    );
    let no_options = interaction(InteractionKind::Choice, &[]);
    assert_eq!(
        interaction_answer(Some(&no_options), true, None),
        InteractionAnswer::Approve
    );
    let free = interaction(InteractionKind::FreeText, &[]);
    assert_eq!(
        interaction_answer(Some(&free), true, None),
        InteractionAnswer::Text("Yes".to_string())
    );
    assert_eq!(
        interaction_answer(Some(&free), true, note()),
        InteractionAnswer::Text("because".to_string())
    );
    assert_eq!(
        interaction_answer(Some(&choice), false, None),
        InteractionAnswer::Deny { feedback: None }
    );
}

#[test]
fn task_statuses_end_activities() {
    assert_eq!(
        activity_outcome(&TaskStatus::Succeeded),
        ActivityOutcome::Succeeded
    );
    assert_eq!(
        activity_outcome(&TaskStatus::Cancelled),
        ActivityOutcome::Cancelled
    );
    assert_eq!(
        activity_outcome(&TaskStatus::Failed {
            message: "boom".to_string()
        }),
        ActivityOutcome::Failed {
            message: "failed: boom".to_string()
        }
    );
    assert_eq!(
        activity_outcome(&TaskStatus::Running { stage: None }),
        ActivityOutcome::Failed {
            message: "running".to_string()
        }
    );
}

#[test]
fn reports_say_what_happened() {
    let record = TaskRecord {
        id: TaskId("task_1".to_string()),
        conversation: None,
        specialist: "coder".to_string(),
        title: "Fix it".to_string(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: PathBuf::from("w"),
        branch: None,
        created_at: Utc::now(),
        status: TaskStatus::Failed {
            message: "tests fail".to_string(),
        },
        run_id: None,
        result: None,
        disposition: TaskDisposition::Pending,
    };
    let empty = TaskResult::default();
    assert_eq!(
        task_report(&record, &empty, &["git was busy".to_string()]),
        "The coder task \"Fix it\" failed: tests fail.\nSummary: (the specialist gave no \
         summary)\nChanged files: none\nNote: git was busy\nThe changes are on the task's \
         branch; the user reviews them in Changes."
    );
    let full = TaskResult {
        summary: "Fixed".to_string(),
        changed_files: vec![ChangedFile {
            path: "gone.js".to_string(),
            change: FileChange::Deleted,
        }],
        ..TaskResult::default()
    };
    assert!(
        task_report(&record, &full, &[])
            .contains("Summary: Fixed\nChanged files:\n- deleted gone.js\n")
    );
}

#[test]
fn guide_me_asks_before_running_a_specialist() {
    let args = DispatchArgs {
        specialist: "coder".to_string(),
        title: "Fix it".to_string(),
        task: "Fix the bug".to_string(),
        constraints: Vec::new(),
        acceptance: Vec::new(),
    };
    let question = dispatch_question(&args);
    assert_eq!(
        question.prompt,
        "Run the coder specialist on \"Fix it\"?\n\nFix the bug"
    );
    let labels: Vec<&str> = question.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["Run it", "Not now"]);
    assert_eq!(
        (
            question.door,
            question.category,
            question.impact,
            question.recommended
        ),
        (Door::TwoWay, DecisionCategory::Code, Impact::High, Some(0))
    );
}
