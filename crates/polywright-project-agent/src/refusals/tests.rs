//! Counting a builder's refused submissions, and saying so in plain words.

use super::*;
use crate::panel_sections::{Plan, Section, save};

#[test]
fn a_worker_refused_three_times_says_so_with_its_last_refusal() {
    let work = tempfile::tempdir().expect("a workspace");
    for reason in ["first", "second", "Not clean yet:\n  the list is empty"] {
        record(work.path(), "board", None, reason);
    }
    let refusals = read(work.path(), "board", None).expect("counted");
    assert_eq!(refusals.count, 3);
    assert_eq!(refusals.last, "Not clean yet:\n  the list is empty");
    assert_eq!(
        explain(work.path(), "board"),
        "submitted 3 times, all refused; last refusal: Not clean yet: the list is empty"
    );
    let file = work
        .path()
        .join(CHECK_DIR)
        .join(REFUSALS_DIR)
        .join("board.md");
    let text = std::fs::read_to_string(file).expect("kept");
    assert!(text.starts_with("# Refused 3 times"), "{text}");
}

#[test]
fn one_refusal_is_said_once_and_an_acceptance_clears_the_count() {
    let work = tempfile::tempdir().expect("a workspace");
    record(work.path(), "board", Some("list"), "no pipe to list-open");
    assert_eq!(
        read(work.path(), "board", Some("list")).map(|r| r.said()),
        Some("submitted once, all refused; last refusal: no pipe to list-open".to_string())
    );
    clear(work.path(), "board", Some("list"));
    assert_eq!(read(work.path(), "board", Some("list")), None);
}

#[test]
fn a_builder_never_refused_ran_out_of_replies() {
    let work = tempfile::tempdir().expect("a workspace");
    assert_eq!(explain(work.path(), "board"), NEVER_SUBMITTED);
}

#[test]
fn a_section_refused_every_time_is_named_after_its_panel() {
    let work = tempfile::tempdir().expect("a workspace");
    let section = |id: &str, done: bool| Section {
        id: id.to_string(),
        done,
        ..Section::default()
    };
    let plan = Plan {
        sections: vec![section("list", false), section("view", true)],
        assembled: false,
    };
    save(work.path(), "board", &plan).expect("planned");
    record(work.path(), "board", Some("list"), "missing export");
    record(work.path(), "board", Some("list"), "missing export");
    record(work.path(), "board", Some("view"), "an old refusal");
    assert_eq!(
        explain(work.path(), "board"),
        "ran out of replies before submitting; the builder of its section list submitted 2 \
         times, all refused; last refusal: missing export"
    );
}

#[test]
fn a_long_refusal_is_cut_on_a_character() {
    let long = "é".repeat(LAST_CHARS + 10);
    let said = Refusals {
        count: 2,
        last: long,
    }
    .said();
    assert!(said.ends_with("..."), "{said}");
    assert_eq!(said.matches('é').count(), LAST_CHARS);
}

#[test]
fn ids_that_cant_name_a_file_count_nothing() {
    let work = tempfile::tempdir().expect("a workspace");
    assert_eq!(file(work.path(), "../up", None), None);
    assert_eq!(file(work.path(), "board", Some("../up")), None);
    record(work.path(), "../up", None, "nothing");
    clear(work.path(), "../up", None);
    assert_eq!(read(work.path(), "../up", None), None);
}

#[test]
fn a_count_file_that_does_not_read_counts_nothing() {
    let work = tempfile::tempdir().expect("a workspace");
    let path = file(work.path(), "board", None).expect("a file");
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
    for text in ["", "# Refused", "# Refused many times\n\nwhy", "nonsense"] {
        std::fs::write(&path, text).expect("written");
        assert_eq!(read(work.path(), "board", None), None, "{text:?}");
    }
}

#[test]
fn a_count_that_cannot_be_kept_is_only_logged() {
    let _t = polywright_testkit::tracing_guard();
    let work = tempfile::tempdir().expect("a workspace");
    // A file where the folder should be.
    std::fs::create_dir_all(work.path().join(CHECK_DIR)).expect("a folder");
    std::fs::write(work.path().join(CHECK_DIR).join(REFUSALS_DIR), "").expect("a file");
    record(work.path(), "board", None, "why");
    assert_eq!(read(work.path(), "board", None), None);
}

#[test]
fn leviaths_words_for_an_ending_without_output_are_replaced() {
    let said = "submitted 2 times, all refused; last refusal: x";
    let run = format!("{RUN_WITHOUT_OUTPUT}; {STAGE_NEVER_SUBMITTED}");
    assert_eq!(reword(&run, said), said);
    assert_eq!(
        reword(&format!("stage summary: {STAGE_NEVER_SUBMITTED}"), said),
        format!("stage summary: {said}")
    );
    assert_eq!(
        reword(
            &format!("panel-1: {WORKER_WITHOUT_OUTPUT}"),
            NEVER_SUBMITTED
        ),
        format!("panel-1: {NEVER_SUBMITTED}")
    );
    assert_eq!(reword("API error: 404", said), "API error: 404");
}

#[test]
fn a_run_that_ended_without_its_output_says_so_plainly() {
    let leviath = format!("{RUN_WITHOUT_OUTPUT}; {STAGE_NEVER_SUBMITTED}");
    assert_eq!(
        plain(TaskStatus::Failed { message: leviath }),
        TaskStatus::Failed {
            message: RUN_ENDED.to_string()
        }
    );
    assert_eq!(plain(TaskStatus::Succeeded), TaskStatus::Succeeded);
}

#[test]
fn the_summary_says_what_a_worker_did_instead_of_leviaths_words() {
    use polywright_backend::tools::{PanelFailed, PanelsDesigned};
    use polywright_core::task::TaskResult;

    let work = tempfile::tempdir().expect("a workspace");
    for reason in ["one", "two", "the table has no rows"] {
        record(work.path(), "board", None, reason);
    }
    let failed = |id: &str| PanelFailed {
        id: id.to_string(),
        why: WORKER_WITHOUT_OUTPUT.to_string(),
    };
    let designed = PanelsDesigned {
        panels: Vec::new(),
        failed: vec![failed("board"), failed("notes")],
        notes: String::new(),
    };
    let mut result = TaskResult {
        summary: serde_json::to_string(&designed).expect("JSON"),
        ..TaskResult::default()
    };
    let mut gathered = crate::panels::Gathered::default();
    gathered.explain(work.path(), Some(&result));
    gathered.report(&mut result);
    for line in [
        "- board: its builder submitted 3 times, all refused; last refusal: the table has no rows",
        "- notes: its builder ran out of replies before submitting",
    ] {
        assert!(result.summary.contains(line), "{line}: {}", result.summary);
    }
    assert!(!result.summary.contains(WORKER_WITHOUT_OUTPUT));
}
