use polywright_core::TaskId;

use super::*;
use crate::report::tests::{idle, machine, project};

fn draft(runs: &[&str]) -> BugDraft {
    BugDraft {
        title: "Export fails".to_string(),
        description: "It stops every time.".to_string(),
        include_conversation: true,
        runs: runs.iter().map(|run| TaskId((*run).to_string())).collect(),
    }
}

#[test]
fn no_reporter_makes_no_report() {
    assert_eq!(NoReporter.make(&draft(&[])), Err(NO_REPORTER.to_string()));
}

#[test]
fn a_report_holds_the_defaults_and_the_draft_s_runs_but_no_conversation() {
    let temp = tempfile::tempdir().unwrap();
    let reporter = BundleReporter {
        parts: machine(temp.path()),
        project: project(temp.path()),
    };
    let crashes = reporter.parts.crashes_dir().unwrap();
    assert!(crate::crash::dismissed(&crashes).is_empty());
    let Report {
        draft: filed,
        bundle,
        files,
    } = reporter.make(&draft(&["t1", "t2"])).unwrap();
    // The draft names only the runs the report holds (t2 never ran), and
    // never the conversation, as the dialog's would.
    assert_eq!(filed.runs, [TaskId("t1".to_string())]);
    assert!(!filed.include_conversation);
    // The crash report that went in is not offered again.
    assert_eq!(crate::crash::dismissed(&crashes).len(), 1);
    assert!(
        bundle.included.contains(&"Task run: Task t1".to_string()),
        "{:?}",
        bundle.included
    );
    assert!(!bundle.included.contains(&"Task run: Task t3".to_string()));
    let names: Vec<&str> = files.iter().map(|file| file.name.as_str()).collect();
    assert!(names.contains(&"system.md"), "{names:?}");
    assert!(
        !names.iter().any(|name| name.starts_with("conversations/")),
        "{names:?}"
    );
    assert!(bundle.summary_markdown.contains("It stops every time."));
}

#[test]
fn a_report_that_cannot_be_saved_says_why() {
    let temp = tempfile::tempdir().unwrap();
    let reporter = BundleReporter {
        parts: idle(),
        project: project(temp.path()),
    };
    assert_eq!(
        reporter.make(&draft(&[])),
        Err(crate::report::NOWHERE_TO_SAVE.to_string())
    );
}
