use polywright_core::DecisionId;
use polywright_core::decision::{DecisionCategory, Impact};
use polywright_core::task::TaskResult;

use super::*;
use crate::fakes::{question_with, record};

fn decision_record(
    door: Door,
    by: DecidedBy,
    status: DecisionStatus,
    revert: Option<&str>,
) -> DecisionRecord {
    DecisionRecord {
        id: DecisionId("dec_1".to_string()),
        at: serde_json::from_value(serde_json::json!("2026-10-18T09:00:00Z")).unwrap(),
        conversation: None,
        task: None,
        summary: "Storage".to_string(),
        choice: "localStorage".to_string(),
        rationale: String::new(),
        door,
        category: DecisionCategory::Dependencies,
        impact: Impact::Low,
        decided_by: by,
        status,
        revert: revert.map(str::to_string),
    }
}

#[test]
fn ids_keep_their_random_end() {
    assert_eq!(short_id("task_0190f2a3b4c5d6e7f8a9b0c1d2e3f4a5"), "#e3f4a5");
    assert_eq!(short_id("t1"), "#t1");
    // Not on a character boundary: shown whole rather than cut.
    assert_eq!(short_id("\u{e9}abcde"), "#\u{e9}abcde");
}

#[test]
fn a_question_numbers_its_options_and_marks_the_recommendation() {
    let q = question_with(
        &[("localStorage", "in this browser"), ("A file", "")],
        true,
        Door::OneWay,
    );
    assert_eq!(
        question(&q),
        "agent asks (a one-way door: hard to undo): Where should todos be kept?\n  \
         1. localStorage: in this browser\n  2. A file (recommended)\n  \
         Answer with /answer N, or in your own words.\n"
    );
}

#[test]
fn a_question_says_how_it_can_be_answered() {
    let options_only = question_with(&[("Yes", ""), ("No", "")], false, Door::TwoWay);
    assert!(question(&options_only).ends_with("  Answer with /answer N.\n"));
    let words_only = question_with(&[], true, Door::TwoWay);
    assert_eq!(
        question(&words_only),
        "agent asks: Where should todos be kept?\n  Answer in your own words.\n"
    );
}

#[test]
fn every_status_has_words() {
    let cases = [
        (TaskStatus::Queued, "queued"),
        (TaskStatus::Starting, "starting"),
        (
            TaskStatus::Running {
                stage: Some("implement".to_string()),
            },
            "running (implement)",
        ),
        (TaskStatus::Running { stage: None }, "running"),
        (
            TaskStatus::NeedsAttention {
                reason: "approve a command".to_string(),
            },
            "needs attention: approve a command",
        ),
        (TaskStatus::Succeeded, "succeeded"),
        (
            TaskStatus::Failed {
                message: "tests failed".to_string(),
            },
            "failed: tests failed",
        ),
        (TaskStatus::Cancelled, "cancelled"),
    ];
    for (task_status, words) in cases {
        assert_eq!(status(&task_status), words);
    }
}

#[test]
fn a_task_line_shows_its_disposition_and_changed_files() {
    let running = record(
        "task_abc123",
        TaskStatus::Starting,
        TaskDisposition::Pending,
    );
    assert_eq!(
        task(&running),
        "task #abc123 (coder: Add due dates): starting\n"
    );

    let mut applied = record(
        "task_abc123",
        TaskStatus::Succeeded,
        TaskDisposition::Applied,
    );
    applied.result = Some(TaskResult {
        summary: "done".to_string(),
        changed_files: vec![
            ChangedFile {
                path: "todo.js".to_string(),
                change: FileChange::Added,
            },
            ChangedFile {
                path: "app.js".to_string(),
                change: FileChange::Modified,
            },
            ChangedFile {
                path: "old.js".to_string(),
                change: FileChange::Deleted,
            },
            ChangedFile {
                path: "new.js".to_string(),
                change: FileChange::Other,
            },
        ],
        ..TaskResult::default()
    });
    assert_eq!(
        task(&applied),
        "task #abc123 (coder: Add due dates): succeeded, applied\n  \
         changed: A todo.js, M app.js, D old.js, R new.js\n"
    );

    // Before it lands, a task's files are its copy's: none are listed.
    let mut pending = applied.clone();
    pending.disposition = TaskDisposition::Pending;
    assert_eq!(
        task(&pending),
        "task #abc123 (coder: Add due dates): succeeded\n"
    );

    let mut discarded = record(
        "task_abc123",
        TaskStatus::Cancelled,
        TaskDisposition::Discarded,
    );
    discarded.result = Some(TaskResult::default());
    assert_eq!(
        task(&discarded),
        "task #abc123 (coder: Add due dates): cancelled, discarded\n"
    );
}

#[test]
fn a_task_line_says_how_its_landing_stands() {
    let mut landed = record(
        "task_abc123",
        TaskStatus::Succeeded,
        TaskDisposition::Landed,
    );
    let conflict = polywright_core::task::OpenConflict {
        path: "a.js".to_string(),
        binary: false,
        unresolved: None,
        compare: String::new(),
        theirs: None,
        ours: None,
    };
    let lines = |record: &TaskRecord| {
        task(record)
            .trim_end()
            .rsplit_once(": ")
            .map(|(_, state)| state.to_string())
            .unwrap()
    };
    assert_eq!(lines(&landed), "succeeded, no files changed");
    let mut landing = polywright_core::task::TaskLanding {
        files: vec!["a.js".to_string()],
        ..polywright_core::task::TaskLanding::default()
    };
    landed.landing = Some(landing.clone());
    assert_eq!(lines(&landed), "succeeded, landed 1 file");
    landing.files.push("b.js".to_string());
    landed.landing = Some(landing.clone());
    assert_eq!(lines(&landed), "succeeded, landed 2 files");

    landed.disposition = TaskDisposition::Resolving;
    landing.conflicts = vec![conflict.clone()];
    landed.landing = Some(landing.clone());
    assert_eq!(lines(&landed), "succeeded, resolving 1 conflict");
    landing.conflicts.push(conflict);
    landed.landing = Some(landing);
    assert_eq!(lines(&landed), "succeeded, resolving 2 conflicts");
    landed.disposition = TaskDisposition::NeedsYou;
    assert_eq!(lines(&landed), "open PolyWright to decide");
    landed.disposition = TaskDisposition::Undone;
    assert_eq!(lines(&landed), "succeeded, undone");
}

#[test]
fn task_and_decision_lists_say_when_they_are_empty() {
    assert_eq!(tasks(&[]), "No tasks yet.\n");
    let one = record("task_1", TaskStatus::Queued, TaskDisposition::Pending);
    assert_eq!(
        tasks(&[&one]),
        "Tasks:\ntask #task_1 (coder: Add due dates): queued\n"
    );
    assert_eq!(decisions(&[]), "No decisions yet.\n");
}

#[test]
fn a_decision_shows_its_door_maker_state_and_undo() {
    let accepted = decision_record(
        Door::TwoWay,
        DecidedBy::Agent,
        DecisionStatus::Accepted,
        Some("git revert the merge"),
    );
    assert_eq!(
        decisions(&[accepted]),
        "Decisions:\n  Storage: localStorage\n    two-way door, dependencies, decided by the \
         Project Agent, accepted\n    to undo: git revert the merge\n"
    );
    let cases = [
        (
            Door::OneWay,
            DecidedBy::User,
            DecisionStatus::Pending,
            "one-way door, dependencies, decided by you, pending",
        ),
        (
            Door::OneWay,
            DecidedBy::User,
            DecisionStatus::Rejected,
            "one-way door, dependencies, decided by you, rejected",
        ),
        (
            Door::TwoWay,
            DecidedBy::User,
            DecisionStatus::Superseded,
            "two-way door, dependencies, decided by you, superseded",
        ),
    ];
    for (door, by, state, words) in cases {
        assert_eq!(
            decision(&decision_record(door, by, state, None)),
            format!("  Storage: localStorage\n    {words}\n")
        );
    }
}

#[test]
fn a_task_line_names_ten_changed_files_and_counts_the_rest() {
    let mut landed = record(
        "task_abc123",
        TaskStatus::Succeeded,
        TaskDisposition::Landed,
    );
    landed.result = Some(TaskResult {
        changed_files: (0..5774)
            .map(|n| ChangedFile {
                path: format!("f{n}.txt"),
                change: FileChange::Added,
            })
            .collect(),
        ..TaskResult::default()
    });
    let text = task(&landed);
    assert_eq!(
        text.lines().nth(1).unwrap(),
        "  changed: A f0.txt, A f1.txt, A f2.txt, A f3.txt, A f4.txt, A f5.txt, A f6.txt, \
         A f7.txt, A f8.txt, A f9.txt, and 5764 more"
    );
}

#[test]
fn a_panel_made_is_said_with_what_it_shows_in_words() {
    let mut made = polywright_core::conversation::PanelMade {
        panel: "shots".to_owned(),
        title: "Shots".to_owned(),
        changed: false,
        shows: vec!["In columns:".to_owned(), "  The shot items".to_owned()],
        version: None,
    };
    assert_eq!(
        panel_made(&made),
        format!("panel made: Shots (shots)\n  In columns:\n    The shot items\n{PANEL_WHERE}")
    );
    made.changed = true;
    made.shows.clear();
    assert_eq!(
        panel_made(&made),
        format!("panel changed: Shots (shots)\n{PANEL_WHERE}")
    );
}
