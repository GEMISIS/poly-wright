//! Report a problem, and the prompt after a crash: choosing what goes in,
//! a conversation's confirmation, the report being made, made, and failed.

use std::path::PathBuf;

use eframe::egui::accesskit::Role;
use polywright_core::clock::{Duration, Timestamp};
use polywright_core::diagnostics::{
    BugDraft, BundleFile, BundleItem, BundleItemKind, BundleResult, CrashReport,
};
use polywright_core::launcher::LauncherEvent;
use polywright_core::{ConversationId, Event, Subject, TaskId};

use egui_kittest::kittest::{NodeT, Queryable};

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The report and crash prompt scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("report", Launch::Project, report),
        Scene::app("report-start", Launch::Start, report_start),
        Scene::app("report-runs", Launch::Project, report_runs),
        Scene::app("report-confirm", Launch::Project, report_confirm),
        Scene::app("report-included", Launch::Project, report_included),
        Scene::app("report-building", Launch::Project, report_building),
        Scene::app("report-done", Launch::Project, report_done),
        Scene::app("report-failed", Launch::Project, report_failed),
        Scene::app("crash-prompt", Launch::Project, crash_prompt),
        Scene::app("crash-prompt-start", Launch::Start, crash_prompt_start),
        Scene::app("report-drafted", Launch::Project, report_drafted),
        Scene::app(
            "report-drafted-excluded",
            Launch::Project,
            report_drafted_excluded,
        ),
        Scene::app("report-review", Launch::Project, report_review),
        Scene::app("report-filing", Launch::Project, report_filing),
        Scene::app("report-filed", Launch::Project, report_filed),
        Scene::app("report-not-filed", Launch::Project, report_not_filed),
    ]
}

fn item(
    kind: BundleItemKind,
    label: &str,
    detail: &str,
    size: Option<u64>,
    on: bool,
) -> BundleItem {
    BundleItem {
        sensitive: kind.is_sensitive(),
        kind,
        label: label.to_string(),
        detail: detail.to_string(),
        size_bytes: size,
        selected_by_default: on,
    }
}

/// What the machine itself offers.
fn own_items(project: bool) -> Vec<BundleItem> {
    let mut items = vec![
        item(
            BundleItemKind::SystemInfo,
            "System info",
            "Version, build, operating system, architecture and display scale.",
            Some(214),
            true,
        ),
        item(
            BundleItemKind::AppLogs,
            "PolyWright logs",
            "What PolyWright recorded over the last 3 days, with keys removed.",
            Some(412_000),
            true,
        ),
        item(
            BundleItemKind::CrashReport("20261019T081207.114Z".to_string()),
            "Crash report",
            "Oct 19 at 8:12 — index out of bounds: the len is 3 but the index is 3",
            Some(18_400),
            true,
        ),
        item(
            BundleItemKind::Settings,
            "PolyWright settings",
            "Your preferences. Keys are never stored here, so none are included.",
            Some(310),
            true,
        ),
    ];
    if project {
        items.push(item(
            BundleItemKind::ProjectConfig,
            "This project’s PolyWright configuration",
            "Its name, description, tools and panels.",
            Some(2_900),
            false,
        ));
    }
    items.push(item(
        BundleItemKind::LeviathDiagnostics,
        "Task runner diagnostics",
        "How specialists are set up to run, with keys removed.",
        None,
        false,
    ));
    items
}

/// A project's offer: its own items, two runs and two conversations.
fn project_items() -> Vec<BundleItem> {
    let mut items = own_items(true);
    for (run, task, title) in [
        ("run_7f3a", "task_2", "Add sign-in with passkeys"),
        ("run_51c0", "task_1", "Fix the roadmap’s date column"),
    ] {
        items.push(item(
            BundleItemKind::Run {
                run: run.to_string(),
                task: Some(TaskId(task.to_string())),
                title: title.to_string(),
            },
            title,
            "Contains the agent’s work and messages.",
            None,
            false,
        ));
    }
    for (id, title, size) in [
        (
            "conv_2",
            "“The release checklist panel doesn’t update after I tick…”",
            48_200,
        ),
        ("conv_1", "Project Creator interview", 21_700),
    ] {
        items.push(item(
            BundleItemKind::Conversation {
                id: ConversationId(id.to_string()),
                title: title.to_string(),
            },
            title,
            "Includes what you and the Project Agent wrote.",
            Some(size),
            false,
        ));
    }
    items
}

/// A project with its panels, the drawer closed.
fn northstar(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
}

/// Report a problem over the project, listing `items`, with a description.
fn opened(stage: &mut Stage, items: Vec<BundleItem>) {
    northstar(stage);
    stage.harness.state_mut().open_report();
    stage.settle();
    stage.launcher_says(LauncherEvent::BundleItems(items));
    stage.type_into(
        Role::MultilineTextInput,
        "What happened?",
        "I ticked the last item on the release checklist and the window closed.",
    );
}

fn report(stage: &mut Stage) {
    opened(stage, own_items(true));
}

fn report_start(stage: &mut Stage) {
    stage.settle();
    stage.harness.state_mut().open_report();
    stage.settle();
    stage.launcher_says(LauncherEvent::BundleItems(own_items(false)));
}

/// Scroll the dialog until the control named `label` shows.
fn reveal(stage: &mut Stage, label: &str) {
    if let Some(node) = stage
        .harness
        .query_all_by_label(label)
        .find(|node| node.accesskit_node().role() != Role::Label)
    {
        node.scroll_to_me();
    }
    stage.settle();
}

/// The checklist's last conversation.
const CONVERSATION: &str = "“The release checklist panel doesn’t update after I tick…”";

fn report_runs(stage: &mut Stage) {
    opened(stage, project_items());
    reveal(stage, "Project Creator interview");
    stage.click("Add sign-in with passkeys");
}

fn report_confirm(stage: &mut Stage) {
    opened(stage, project_items());
    reveal(stage, "Project Creator interview");
    stage.click(CONVERSATION);
}

fn report_included(stage: &mut Stage) {
    report_confirm(stage);
    stage.click("Include");
}

fn report_building(stage: &mut Stage) {
    opened(stage, project_items());
    stage.click("Create report");
}

fn result() -> BundleResult {
    BundleResult {
        path: PathBuf::from("/Users/sam/Downloads/polywright-report-20261019-143012.zip"),
        summary_markdown: "### What happened\n\nThe window closed.".to_string(),
        included: vec![
            "System info".to_string(),
            "PolyWright logs".to_string(),
            "Crash report from Oct 19, 08:12 UTC".to_string(),
            "PolyWright settings".to_string(),
        ],
        excluded: vec!["Task runner diagnostics".to_string()],
    }
}

fn report_done(stage: &mut Stage) {
    report_building(stage);
    stage.launcher_says(LauncherEvent::BundleBuilt(Ok(result())));
}

fn report_failed(stage: &mut Stage) {
    report_building(stage);
    stage.launcher_says(LauncherEvent::BundleBuilt(Err(
        "PolyWright can’t write to your Downloads folder. Check that there’s space, then try again."
            .to_string(),
    )));
}

fn crash() -> CrashReport {
    CrashReport {
        id: "20261019T081207.114Z".to_string(),
        at: Timestamp::now() - Duration::minutes(12),
        version: "0.1.0 (development build)".to_string(),
        os: "macos aarch64".to_string(),
        message: "index out of bounds: the len is 3 but the index is 3".to_string(),
        backtrace: String::new(),
        unclean_exit: false,
        contained: false,
        thread: Some("main".to_string()),
        location: Some("crates/polywright-ui/src/views/panel_frame.rs:212:9".to_string()),
        log_tail: Vec::new(),
    }
}

fn crash_prompt(stage: &mut Stage) {
    northstar(stage);
    stage.launcher_says(LauncherEvent::Crashes(vec![crash()]));
}

fn crash_prompt_start(stage: &mut Stage) {
    stage.settle();
    let mut older = crash();
    older.id = "20261018T200000.000Z".to_string();
    older.at = Timestamp::now() - Duration::days(1);
    stage.launcher_says(LauncherEvent::Crashes(vec![crash(), older]));
}

/// A draft from the Project Agent that proposes the conversation.
fn report_drafted(stage: &mut Stage) {
    northstar(stage);
    stage.emit(Event::BugReportDraft(BugDraft {
        title: "The release checklist doesn’t update".to_string(),
        description: "Steps: tick the last item on the release checklist.\nExpected: it shows \
                      done.\nActual: the window closed."
            .to_string(),
        include_conversation: true,
        runs: vec![TaskId("task_2".to_string())],
    }));
    stage.settle();
    stage.launcher_says(LauncherEvent::BundleItems(project_items()));
}

fn report_drafted_excluded(stage: &mut Stage) {
    report_drafted(stage);
    stage.click("Exclude conversation");
}

/// Report a problem where the task runner reaches GitHub, asked to file.
fn asked_to_file(stage: &mut Stage) {
    northstar(stage);
    stage.emit(Event::Integrations { github_mcp: true });
    stage.settle();
    stage.harness.state_mut().open_report();
    stage.settle();
    stage.launcher_says(LauncherEvent::BundleItems(own_items(true)));
    stage.type_into(
        Role::MultilineTextInput,
        "What happened?",
        "I ticked the last item on the release checklist and the window closed.",
    );
    stage.click("File on GitHub");
    stage.launcher_says(LauncherEvent::BundleBuilt(Ok(result())));
    stage.launcher_says(LauncherEvent::BundleFiles {
        path: result().path,
        files: vec![
            BundleFile {
                name: "system.md".to_string(),
                text: "# System info\n\n- Version: 0.1.0\n- Build: development build\n\
                       - Operating system: macOS (macos)\n- Architecture: aarch64"
                    .to_string(),
            },
            BundleFile {
                name: "logs/polywright.log".to_string(),
                text: "2026-10-19T08:12:07Z  WARN polywright_ui: index out of bounds".to_string(),
            },
        ],
    });
    stage.harness.hover_at(eframe::egui::pos2(5.0, 5.0));
    stage.settle();
}

fn report_review(stage: &mut Stage) {
    asked_to_file(stage);
}

fn report_filing(stage: &mut Stage) {
    asked_to_file(stage);
    stage.click("File on GitHub");
}

fn report_filed(stage: &mut Stage) {
    report_filing(stage);
    stage.emit(Event::BugReportFiled {
        url: "https://github.com/GEMISIS/poly-wright/issues/42".to_string(),
    });
    stage.settle();
}

fn report_not_filed(stage: &mut Stage) {
    report_filing(stage);
    stage.emit(Event::Refused {
        subject: Subject::BugReport,
        message: "The task runner has no GitHub server set up, so PolyWright can’t file this \
                  itself. Open the issue in your browser instead."
            .to_string(),
    });
    stage.settle();
}
