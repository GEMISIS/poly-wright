//! Tests for the Report dialog's state: what it starts with chosen, what it
//! asks the launcher for, and what it says.

use std::path::PathBuf;

use polywright_core::ConversationId;
use polywright_core::diagnostics::BundleResult;

use super::*;

pub(crate) fn item(kind: BundleItemKind, label: &str, size: Option<u64>, on: bool) -> BundleItem {
    BundleItem {
        sensitive: kind.is_sensitive(),
        kind,
        label: label.to_string(),
        detail: format!("About {label}."),
        size_bytes: size,
        selected_by_default: on,
    }
}

/// What a project's report can hold: the system info (on), a crash (off),
/// the task runner's diagnostics (off, no size), two runs and a
/// conversation that claims to be on by default.
pub(crate) fn items() -> Vec<BundleItem> {
    vec![
        item(BundleItemKind::SystemInfo, "System info", Some(200), true),
        item(
            BundleItemKind::CrashReport("c1".to_string()),
            "Crash report",
            Some(1_500),
            false,
        ),
        item(
            BundleItemKind::LeviathDiagnostics,
            "Task runner diagnostics",
            None,
            false,
        ),
        item(
            BundleItemKind::Run {
                run: "run_1".to_string(),
                task: Some(TaskId("t1".to_string())),
                title: "Add login".to_string(),
            },
            "Add login",
            None,
            false,
        ),
        item(
            BundleItemKind::Run {
                run: "run_2".to_string(),
                task: None,
                title: "Old run".to_string(),
            },
            "Old run",
            None,
            false,
        ),
        item(
            BundleItemKind::Conversation {
                id: ConversationId("conv_1".to_string()),
                title: "Planning".to_string(),
            },
            "Planning",
            Some(9_000),
            true,
        ),
    ]
}

fn chosen_labels(report: &Report) -> Vec<String> {
    report
        .chosen()
        .iter()
        .map(|row| row.item.label.clone())
        .collect()
}

pub(crate) fn result() -> BundleResult {
    BundleResult {
        path: PathBuf::from("/Users/sam/Downloads/polywright-report-1.zip"),
        summary_markdown: "### What happened\n\nIt broke.".to_string(),
        included: vec!["System info".to_string()],
        excluded: Vec::new(),
    }
}

#[test]
fn a_report_asks_for_its_list_and_starts_from_the_defaults() {
    let root = PathBuf::from("/work/northstar");
    let (mut report, list) = Report::new(Some(root.clone()), Vec::new());
    assert_eq!(
        list,
        LauncherCommand::ListBundleItems {
            project: Some(root)
        }
    );
    assert!(!report.can_create(), "nothing is listed yet");
    report.listed(items());
    assert_eq!(chosen_labels(&report), ["System info"]);
    assert_eq!(report.chosen_bytes(), 200);
    assert!(report.can_create());
}

#[test]
fn a_crash_report_opens_with_its_crash_chosen_and_a_draft_with_its_runs() {
    let (mut report, _) = Report::new(None, vec!["c1".to_string()]);
    report.listed(items());
    assert_eq!(chosen_labels(&report), ["System info", "Crash report"]);

    let draft = BugDraft {
        title: "Login fails".to_string(),
        description: "It spins forever.".to_string(),
        include_conversation: true,
        runs: vec![TaskId("t1".to_string())],
    };
    let (mut report, list) = Report::drafted(None, draft);
    assert_eq!(list, LauncherCommand::ListBundleItems { project: None });
    assert_eq!(report.title, "Login fails");
    assert_eq!(report.description, "It spins forever.");
    report.listed(items());
    assert_eq!(
        chosen_labels(&report),
        ["System info", "Add login"],
        "a conversation is never chosen without the user confirming it"
    );
}

#[test]
fn creating_sends_what_was_chosen_and_waits() {
    let (mut report, _) = Report::new(None, Vec::new());
    report.listed(items());
    report.title = "  Login fails ".to_string();
    report.description = " It spins. ".to_string();
    report.confirming = Some(5);
    let command = report.create("2".to_string());
    assert_eq!(
        command,
        LauncherCommand::BuildBundle(BundleRequest {
            project: None,
            items: vec![BundleItemKind::SystemInfo],
            title: "Login fails".to_string(),
            description: "It spins.".to_string(),
            display_scale: Some("2".to_string()),
        })
    );
    assert_eq!(report.stage, Stage::Building);
    assert_eq!(report.confirming, None);
    assert!(!report.can_create(), "one report at a time");
}

#[test]
fn a_built_report_dismisses_the_crashes_in_it_and_a_failure_can_be_tried_again() {
    let (mut report, _) = Report::new(None, vec!["c1".to_string()]);
    report.listed(items());
    report.create("1".to_string());
    assert_eq!(
        report.built(Ok(result())),
        [LauncherCommand::DismissCrash("c1".to_string())]
    );
    assert_eq!(report.stage, Stage::Done(result()));

    report.stage = Stage::Building;
    assert!(report.built(Err("no room".to_string())).is_empty());
    assert_eq!(report.stage, Stage::Failed("no room".to_string()));
    assert!(report.can_create());
}

#[test]
fn nothing_chosen_means_nothing_to_create() {
    let (mut report, _) = Report::new(None, Vec::new());
    report.listed(items());
    for row in report.rows.iter_mut().flatten() {
        row.chosen = false;
    }
    assert!(!report.can_create());
    assert_eq!(report.chosen_bytes(), 0);
}

#[test]
fn the_issue_is_titled_by_the_user_or_their_first_line() {
    let (mut report, _) = Report::new(None, Vec::new());
    assert_eq!(report.issue_title(), UNTITLED);
    report.description = "\n  \nThe window closed when I ticked the box\nmore".to_string();
    assert_eq!(
        report.issue_title(),
        "The window closed when I ticked the box"
    );
    report.description = "word ".repeat(40);
    assert_eq!(report.issue_title().chars().count(), MAX_TITLE);
    report.title = " Crash on tick ".to_string();
    assert_eq!(report.issue_title(), "Crash on tick");
}

#[test]
fn sizes_and_scales_read_as_people_say_them() {
    assert_eq!(size_text(0), "0 bytes");
    assert_eq!(size_text(999), "999 bytes");
    assert_eq!(size_text(1_000), "1 KB");
    assert_eq!(size_text(412_001), "413 KB");
    assert_eq!(size_text(1_000_000), "1.0 MB");
    assert_eq!(size_text(1_430_000), "1.5 MB");
    assert_eq!(scale_text(2.0), "2");
    assert_eq!(scale_text(1.5), "1.5");
    assert_eq!(scale_text(1.333_333), "1.33");
}
