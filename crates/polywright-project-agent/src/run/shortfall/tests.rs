//! Tests for what a continued run is told and how its report words it.

use polywright_core::ItemId;
use polywright_core::kind::KindId;

use super::*;

fn diff(check: &str, file: Option<&str>) -> RepairDiff {
    RepairDiff {
        check: check.to_owned(),
        expected: "2 s".to_owned(),
        found: "1 s".to_owned(),
        repair_hint: "Make it 2 seconds long.".to_owned(),
        file: file.map(str::to_owned),
        params: Vec::new(),
        off: None,
    }
}

fn theme() -> ItemKey {
    ItemKey {
        kind: KindId::new("sound").unwrap(),
        id: ItemId("theme".to_owned()),
    }
}

fn repair(failures: &[&str], repairs: &[&str]) -> Repair {
    let task = |id: &&str| TaskId((*id).to_owned());
    Repair {
        item: theme(),
        slot: "audio".to_owned(),
        agent: "composer".to_owned(),
        asked: "A calm theme".to_owned(),
        failures: failures
            .iter()
            .map(|id| Failure {
                task: task(id),
                diffs: Vec::new(),
                late: false,
            })
            .collect(),
        repairs: repairs.iter().map(task).collect(),
        running: false,
        sha256: None,
        exhausted: false,
        conversation: None,
    }
}

#[test]
fn a_run_is_told_each_part_and_every_problem_then_what_to_do() {
    let parts = [(
        theme(),
        "audio".to_owned(),
        vec![
            diff("audio@1 /seconds", None),
            diff("audio@1 /loop", Some("audio")),
        ],
    )];
    assert_eq!(
        told_text(&parts),
        "PolyWright checked what this run handed back, and it can't be kept as it is.\n\n\
         sound/theme's audio came back lacking:\n\
         - audio@1 /seconds: expected 2 s, found 1 s. Make it 2 seconds long.\n\
         - audio@1 /loop (audio): expected 2 s, found 1 s. Make it 2 seconds long.\n\n\
         Make it again so every line above holds, changing nothing else about it, and hand it \
         back the same way under the same name."
    );
}

#[test]
fn a_part_was_continued_when_every_repair_it_lists_is_the_task_that_first_failed() {
    assert!(continued(&repair(&["t1", "t1"], &["t1"])));
    assert!(continued(&repair(&["t1", "t1", "t1"], &["t1", "t1"])));
    // Repair tasks are other tasks; and with none sent, or nothing failed,
    // nothing was continued.
    assert!(!continued(&repair(&["t1", "t2"], &["t2"])));
    assert!(!continued(&repair(&["t1"], &[])));
    assert!(!continued(&repair(&[], &["t1"])));
}

#[test]
fn a_report_says_how_often_the_run_was_continued_and_names_each_answer() {
    assert_eq!(tried(1), "its run was continued once with what was found");
    assert_eq!(
        tried(2),
        "its run was continued 2 times with what was found"
    );
    let task = TaskId("t1".to_owned());
    assert_eq!(attempt(0, &task), "The run (t1) first came back lacking:");
    assert_eq!(
        attempt(2, &task),
        "After continuation 2 it came back lacking:"
    );
}

#[test]
fn a_failure_to_continue_says_what_stands_and_why() {
    let error = BackendError::Rejected("the run has not finished".to_owned());
    assert_eq!(
        not_continued(&error),
        "What it made breaks its piece's contract, and PolyWright couldn't continue its run to \
         have it made again: the backend refused the request: the run has not finished"
    );
}
