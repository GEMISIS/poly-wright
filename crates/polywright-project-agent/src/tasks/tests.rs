//! Task helpers: backend readiness, answers to specialists, outcomes and
//! reports.

use std::path::PathBuf;

use polywright_backend::{BackendStatus, InteractionKind};
use polywright_core::decision::{DecisionCategory, Door, Impact};
use polywright_core::task::{ChangedFile, FileChange};

use super::*;
use crate::model_hint::{CHECK_MODELS, with_model_hint};
use crate::task_report::landing_report;

#[test]
fn a_task_that_cannot_reach_its_model_says_to_check_the_keys_or_connection() {
    let hinted = |message: &str| match with_model_hint(failed(message.to_string())) {
        TaskStatus::Failed { message } => message,
        other => unreachable!("{other:?}"),
    };
    for trouble in [
        "stage 'plan' has no usable provider (tried: meta). Configure one with `lev setup`.",
        "stage 'plan' names meta/muse-spark-1.3, which provider 'meta' does not serve.",
        "inference failed: 401 Unauthorized",
        "Invalid API key",
        "connection refused ",
        "the request timed out",
    ] {
        let message = hinted(trouble);
        assert_eq!(message, format!("{} {CHECK_MODELS}", trouble.trim_end()));
        // Said once, however often it passes through.
        assert_eq!(hinted(&message), message);
    }
    assert!(CHECK_MODELS.contains("Leviath order"));
    assert!(CHECK_MODELS.contains("role lists"));
    assert!(!CHECK_MODELS.contains("Muse"));
    // Other failures, and other statuses, are left as they are: a provider
    // that refused a setting was reached, key and all.
    assert_eq!(hinted("the tests failed"), "the tests failed");
    let refused = "API error: [bad-request] HTTP 400: `lowest` for `resolution` is invalid - \
                   the provider rejected the request itself";
    assert_eq!(hinted(refused), refused);
    assert_eq!(
        with_model_hint(TaskStatus::Succeeded),
        TaskStatus::Succeeded
    );
}

#[test]
fn only_a_waiting_or_ended_task_says_a_sentence_on_its_activity() {
    for quiet in [
        TaskStatus::Queued,
        TaskStatus::Starting,
        TaskStatus::Running {
            stage: Some("build".to_string()),
        },
    ] {
        assert_eq!(status_detail(&quiet), None, "{quiet:?}");
    }
    assert_eq!(
        status_detail(&TaskStatus::NeedsAttention {
            reason: "an approval".to_string()
        })
        .as_deref(),
        Some("needs attention: an approval")
    );
    assert_eq!(
        status_detail(&TaskStatus::Succeeded).as_deref(),
        Some("succeeded")
    );
}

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
    let short = backend_problem(&BackendStatus::NeedsProvider {
        problem: "default_provider = 'anthropic' is not configured".to_string(),
        remedy: "Run `lev setup`".to_string(),
    })
    .unwrap();
    assert!(short.contains("no model provider"), "{short}");
    assert!(!short.contains("lev setup"), "{short}");
}

fn interaction(kind: InteractionKind, options: &[&str]) -> Interaction {
    Interaction {
        id: "i".to_string(),
        kind,
        prompt: "?".to_string(),
        options: options.iter().map(|o| o.to_string()).collect(),
        tool: None,
        answer_options: Vec::new(),
        call: None,
    }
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
        base: None,
        created_at: Timestamp::now(),
        status: TaskStatus::Failed {
            message: "tests fail".to_string(),
        },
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
    let empty = TaskResult {
        notes: vec!["git was busy".to_string()],
        ..TaskResult::default()
    };
    assert_eq!(
        task_report(&record, &empty),
        "The coder task \"Fix it\" failed: tests fail.\nSummary: (the specialist gave no \
         summary)\nChanged files: none\nNote: git was busy\nIts changes did not land in the \
         project. The user can see what it did and land it anyway from its card."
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
        task_report(&record, &full).contains("Summary: Fixed\nChanged files:\n- deleted gone.js\n")
    );
    // A copy's build folder of thousands of files is named twenty at a
    // time, then counted.
    let many = TaskResult {
        changed_files: (0..5774)
            .map(|n| ChangedFile {
                path: format!("build/f{n}"),
                change: FileChange::Added,
            })
            .collect(),
        ..TaskResult::default()
    };
    let report = task_report(&record, &many);
    assert!(
        report.contains("- added build/f19\n- and 5754 more\n"),
        "{report}"
    );
    assert!(!report.contains("build/f20"), "{report}");
}

#[test]
fn a_report_says_what_became_of_the_changes() {
    let mut record = TaskRecord {
        id: TaskId("task_1".to_string()),
        conversation: None,
        specialist: "coder".to_string(),
        title: "Fix it".to_string(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: PathBuf::from("w"),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status: TaskStatus::Succeeded,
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
    let conflict = polywright_core::task::OpenConflict {
        path: "a.js".to_string(),
        binary: false,
        unresolved: None,
        compare: String::new(),
        theirs: None,
        ours: None,
    };
    let mut said = |disposition: TaskDisposition, files: usize, conflicts: usize| {
        record.disposition = disposition;
        record.landing = Some(polywright_core::task::TaskLanding {
            files: vec!["x".to_string(); files],
            conflicts: vec![conflict.clone(); conflicts],
            ..polywright_core::task::TaskLanding::default()
        });
        landing_report(&record)
    };
    assert_eq!(said(TaskDisposition::Landed, 0, 0), "It changed no files.");
    assert!(said(TaskDisposition::Landed, 1, 0).starts_with("Its changes (1 file) are in"));
    assert!(said(TaskDisposition::Landed, 2, 0).starts_with("Its changes (2 files) are in"));
    assert!(said(TaskDisposition::Resolving, 1, 1).contains("settling 1 file that"));
    assert!(said(TaskDisposition::Resolving, 1, 2).contains("settling 2 files that"));
    assert!(said(TaskDisposition::NeedsYou, 0, 1).contains("1 file also changed"));
    assert!(said(TaskDisposition::NeedsYou, 0, 3).contains("3 files also changed"));
    assert!(said(TaskDisposition::Discarded, 0, 0).starts_with("It was stopped"));
    assert!(said(TaskDisposition::Undone, 0, 0).starts_with("Its changes did not land"));
    assert_eq!(plural(1, "a", "b"), "a");
    assert_eq!(plural(0, "a", "b"), "b");
}

#[test]
fn a_workspace_s_changes_read_as_a_result_lists_them() {
    use polywright_core::landing::FileChange as Landed;
    let cases = [
        (Landed::Added("a".to_string()), FileChange::Added),
        (Landed::Modified("m".to_string()), FileChange::Modified),
        (Landed::Deleted("d".to_string()), FileChange::Deleted),
    ];
    for (change, expected) in cases {
        assert_eq!(changed_file(&change).change, expected);
    }
    assert_eq!(changed_file(&Landed::Added("a".to_string())).path, "a");
}

/// The lines of `help` that come after the question: the shape the UI reads.
fn help_lines(help: &str) -> Vec<&str> {
    help.strip_prefix('\n').unwrap().lines().collect()
}

#[test]
fn a_specialists_question_says_what_approve_does() {
    let choice = interaction(InteractionKind::Choice, &["a.js", "b.js", "c.js"]);
    assert_eq!(
        help_lines(&answer_help(&choice)),
        [
            "Options:",
            "- a.js",
            "- b.js",
            "- c.js",
            "Approve chooses \"a.js\""
        ]
    );
    assert_eq!(
        help_lines(&answer_help(&interaction(InteractionKind::FreeText, &[]))),
        ["Approve sends your note as the answer, or \"Yes\" without one"]
    );
    assert_eq!(
        help_lines(&answer_help(&interaction(InteractionKind::Confirm, &[]))),
        ["Approve answers \"yes\""]
    );
    let mut tool = interaction(InteractionKind::ToolApproval, &[]);
    tool.tool = Some("shell: npm test".to_string());
    assert_eq!(
        help_lines(&answer_help(&tool)),
        ["Approve runs \"shell: npm test\" once"]
    );
    // Nothing to say: the plain prompt and an Approve button.
    for plain in [
        interaction(InteractionKind::Choice, &[]),
        interaction(InteractionKind::ToolApproval, &[]),
    ] {
        assert_eq!(answer_help(&plain), "");
    }
    assert_eq!(task_label("coder", "Fix it"), "coder: Fix it");
}

#[test]
fn guide_me_asks_before_running_a_specialist() {
    let args = DispatchArgs {
        copy: Vec::new(),
        repairing: None,
        specialist: "coder".to_string(),
        title: "Fix it".to_string(),
        task: "Fix the bug".to_string(),
        constraints: Vec::new(),
        acceptance: Vec::new(),
        live_view: false,
        items: Vec::new(),
        target: None,
        new_panels: Vec::new(),
        focus: None,
        ambiguous: false,
        animation: None,
        slot: None,
        count: None,
        missing: false,
        file: None,
        inputs: Default::default(),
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
            question.recommended,
            question.allow_free_text
        ),
        (
            Door::TwoWay,
            DecisionCategory::Code,
            Impact::High,
            Some(0),
            false
        )
    );
}
