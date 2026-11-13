//! Which run is the task's own and what it was asked, which files the
//! run made, whether each is in the project, and what its list is read from.

use polywright_core::agents::{AgentNode, AgentTree};
use polywright_core::task::{
    ChangedFile, FileChange, OpenConflict, RunOutput, TaskDisposition, TaskLanding, TaskResult,
};
use polywright_core::{TaskStatus, TaskStatus::*};

use super::*;
use crate::tests::fixtures::task;

fn root(run: &str, label: &str) -> AgentNode {
    AgentNode::new(run, None, label)
}

#[test]
fn the_task_s_own_run_is_the_one_it_names_or_the_first_root() {
    let mut record = task("t", "Notes", Succeeded);
    // A run whose parent the tree does not hold is a root too.
    let lone = AgentNode::new("r", Some("gone"), "Writer");
    let tree = AgentTree {
        nodes: vec![lone.clone(), root("p", "Planner")],
    };
    assert!(is_the_task_s(&record, &tree, &lone));
    assert!(!is_the_task_s(&record, &tree, &root("p", "Planner")));
    assert!(!is_the_task_s(&record, &AgentTree::default(), &lone));
    record.run_id = Some("p".to_string());
    assert!(is_the_task_s(&record, &tree, &root("p", "Planner")));
    assert!(!is_the_task_s(&record, &tree, &lone));
}

#[test]
fn the_task_s_own_run_says_what_the_task_asked_unless_its_row_does() {
    let mut record = task("t", "Tidy the release notes", Succeeded);
    let writer = root("r", "Writer");
    assert_eq!(
        asked(&record, &writer).as_deref(),
        Some("Tidy the release notes")
    );
    assert_eq!(asked(&record, &root("r", " tidy the RELEASE notes ")), None);
    record.title = " ".to_string();
    record.instructions = "\n  Sort the list.\nThen stop.".to_string();
    assert_eq!(asked(&record, &writer).as_deref(), Some("Sort the list."));
    record.instructions = "  \n".to_string();
    assert_eq!(asked(&record, &writer), None);
}

/// A finished task as `status` and `disposition`, whose run handed back
/// `cover.png` (twice) and a nameless file, and landed `landed`.
fn handed_back(status: TaskStatus, disposition: TaskDisposition, landed: &[&str]) -> TaskRecord {
    let output = |path: &str| RunOutput {
        path: path.to_string(),
        mime: "image/png".to_string(),
        sha256: Some("abc".to_string()),
        ..RunOutput::default()
    };
    let mut record = task("t", "Notes", status);
    record.disposition = disposition;
    record.landing = Some(TaskLanding {
        files: landed.iter().map(ToString::to_string).collect(),
        ..TaskLanding::default()
    });
    record.result = Some(TaskResult {
        outputs: vec![output("cover.png"), output("cover.png"), output("")],
        changed_files: vec![ChangedFile {
            path: "applied.png".to_string(),
            change: FileChange::Added,
        }],
        ..TaskResult::default()
    });
    record
}

/// Whether the run's one file is in the project, for `record`.
fn kept_of(record: &TaskRecord) -> Kept {
    let made = made(record);
    assert_eq!(made.len(), 1, "once, and never nameless");
    assert_eq!(made[0].mime, "image/png");
    assert_eq!(made[0].sha256.as_deref(), Some("abc"));
    made[0].kept
}

#[test]
fn a_file_the_run_made_opens_only_once_it_landed() {
    let mut record = task("t", "Notes", Succeeded);
    assert_eq!(made(&record), Vec::new(), "no result yet");
    use TaskDisposition as D;
    let cases = [
        (Succeeded, D::Landed, &["cover.png"][..], Kept::InProject),
        (Succeeded, D::Resolving, &["cover.png"], Kept::InProject),
        (
            Succeeded,
            D::Landed,
            &["other.md"],
            Kept::Away(NOT_IN_PROJECT),
        ),
        (Succeeded, D::Landed, &[], Kept::Away(NOT_IN_PROJECT)),
        (Succeeded, D::Pending, &[], Kept::Away(NOT_YET)),
        (
            Running { stage: None },
            D::Pending,
            &[],
            Kept::Away(NOT_YET),
        ),
        (Succeeded, D::NeedsYou, &[], Kept::Away(NOT_YET)),
        (Succeeded, D::Applied, &[], Kept::Away(NOT_IN_PROJECT)),
        (
            Failed {
                message: "no".to_string(),
            },
            D::Pending,
            &[],
            Kept::Away(NOT_KEPT),
        ),
        (Cancelled, D::Discarded, &[], Kept::Away(NOT_KEPT)),
        (Succeeded, D::Undone, &["cover.png"], Kept::Away(NOT_KEPT)),
    ];
    for (status, disposition, landed, expected) in cases {
        let record = handed_back(status.clone(), disposition, landed);
        assert_eq!(
            kept_of(&record),
            expected,
            "{status:?} {disposition:?} {landed:?}"
        );
    }
    // Round 4: a merged branch holds what it changed.
    record = handed_back(Succeeded, D::Applied, &[]);
    if let Some(result) = record.result.as_mut() {
        result.outputs[0].path = "applied.png".to_string();
    }
    assert_eq!(made(&record)[0].kept, Kept::InProject);
}

#[test]
fn a_file_still_in_conflict_is_not_in_the_project_yet() {
    let conflict: OpenConflict =
        serde_json::from_value(serde_json::json!({"path": "cover.png"})).unwrap();
    for disposition in [TaskDisposition::Resolving, TaskDisposition::NeedsYou] {
        let mut record = handed_back(Succeeded, disposition, &["cover.png"]);
        if let Some(landing) = record.landing.as_mut() {
            landing.conflicts = vec![conflict.clone()];
        }
        assert_eq!(kept_of(&record), Kept::Away(NOT_YET), "{disposition:?}");
    }
}

#[test]
fn the_made_list_is_read_again_when_what_it_reads_changes() {
    let first = handed_back(Succeeded, TaskDisposition::Landed, &["cover.png"]);
    let mut second = first.clone();
    if let Some(result) = second.result.as_mut() {
        result.outputs[0].sha256 = Some("other".to_string());
    }
    // Same standing, same counts, different outputs: a new key.
    assert_eq!(made_key(&first).0, made_key(&second).0);
    assert_ne!(made_key(&first), made_key(&second));
    assert_eq!(made_key(&first), made_key(&first.clone()));
    let mut conflicted = first.clone();
    if let Some(landing) = conflicted.landing.as_mut() {
        landing.conflicts =
            vec![serde_json::from_value(serde_json::json!({"path": "cover.png"})).unwrap()];
    }
    assert_ne!(made_key(&first), made_key(&conflicted));
    assert_ne!(made_key(&first), made_key(&task("t", "Notes", Succeeded)));
}
