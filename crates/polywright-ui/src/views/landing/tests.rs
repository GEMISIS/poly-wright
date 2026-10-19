use polywright_core::task::{TaskDisposition, TaskLanding};

use super::*;
use crate::tests::fixtures::{conflicted_task, finished_task, landed_task, open_conflict, task};

fn with(disposition: TaskDisposition, status: TaskStatus) -> TaskRecord {
    TaskRecord {
        disposition,
        ..task("t", "T", status)
    }
}

fn failed() -> TaskStatus {
    TaskStatus::Failed {
        message: "x".to_string(),
    }
}

#[test]
fn every_disposition_and_status_has_a_standing() {
    let problem = TaskRecord {
        landing: Some(TaskLanding {
            problem: Some("No.".to_string()),
            ..TaskLanding::default()
        }),
        ..finished_task("t", "T")
    };
    let needs = conflicted_task(
        "t",
        "T",
        TaskDisposition::NeedsYou,
        vec![
            open_conflict("a", Some("why")),
            open_conflict("b", None),
            open_conflict("c", Some("why")),
        ],
    );
    let resolving = conflicted_task(
        "t",
        "T",
        TaskDisposition::Resolving,
        vec![open_conflict("a", None), open_conflict("b", None)],
    );
    let cases = [
        (landed_task("t", "T", &["a", "b"]), Standing::Landed(2)),
        (landed_task("t", "T", &[]), Standing::NoFiles),
        (resolving, Standing::Resolving(2)),
        (needs, Standing::NeedsYou(2)),
        (
            with(TaskDisposition::Undone, TaskStatus::Succeeded),
            Standing::Undone,
        ),
        (
            with(TaskDisposition::Applied, TaskStatus::Succeeded),
            Standing::Applied,
        ),
        (
            with(TaskDisposition::Discarded, TaskStatus::Cancelled),
            Standing::Stopped,
        ),
        (
            with(TaskDisposition::Pending, TaskStatus::Cancelled),
            Standing::Stopped,
        ),
        (
            with(TaskDisposition::Discarded, TaskStatus::Succeeded),
            Standing::Discarded,
        ),
        (with(TaskDisposition::Pending, failed()), Standing::Failed),
        (problem, Standing::Problem),
        (finished_task("t", "T"), Standing::Landing),
        (
            with(TaskDisposition::Pending, TaskStatus::Queued),
            Standing::Working,
        ),
    ];
    for (record, expected) in cases {
        assert_eq!(standing(&record), expected, "{record:?}");
    }
}

#[test]
fn each_standing_reads_in_words_and_a_tone() {
    let cases = [
        (Standing::Working, "Working", Tone::Info),
        (Standing::Landing, "Landing the changes…", Tone::Info),
        (Standing::Landed(1), "Landed · 1 file", Tone::Success),
        (Standing::Landed(4), "Landed · 4 files", Tone::Success),
        (Standing::NoFiles, "Done · no files changed", Tone::Success),
        (Standing::Resolving(1), "Resolving 1 conflict…", Tone::Info),
        (Standing::Resolving(3), "Resolving 3 conflicts…", Tone::Info),
        (Standing::NeedsYou(1), "1 file needs you", Tone::Warning),
        (Standing::NeedsYou(2), "2 files need you", Tone::Warning),
        (Standing::Undone, "Undone", Tone::Neutral),
        (Standing::Stopped, "Stopped", Tone::Neutral),
        (Standing::Failed, "Didn't land", Tone::Danger),
        (Standing::Problem, "Didn't land", Tone::Danger),
        (Standing::Applied, "Changes applied", Tone::Success),
        (Standing::Discarded, "Changes discarded", Tone::Neutral),
    ];
    for (standing, text, tone) in cases {
        assert_eq!(words(standing), (text.to_string(), tone), "{standing:?}");
    }
}

#[test]
fn a_list_row_says_a_failure_first() {
    assert_eq!(
        row_state(&with(TaskDisposition::Pending, failed())),
        ("Failed".to_string(), Tone::Danger)
    );
    assert_eq!(
        row_state(&landed_task("t", "T", &["a"])),
        ("Landed · 1 file".to_string(), Tone::Success)
    );
}

#[test]
fn confirmations_name_the_task() {
    assert_eq!(undo_title("Add auth"), "Undo “Add auth”?");
    assert_eq!(land_title("Add auth"), "Land what “Add auth” did?");
    assert_eq!(counted(0, "file", "files"), "0 files");
}
