//! The project window: the toolbar's agent pill, the nav's states, the
//! panel container's states, Project start, History and Decisions, with
//! the drawer open and closed, and their empty and loading states.

use eframe::egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::manifest::ProjectManifest;
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{ActivityId, ActivityKind, Event, TaskId, TaskStatus, TurnId};

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The project window's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("project-start", Launch::Project, project_start),
        Scene::app(
            "project-start-closed",
            Launch::Project,
            project_start_closed,
        ),
        Scene::app("project-start-empty", Launch::Project, project_start_empty),
        Scene::app(
            "project-start-scrolled",
            Launch::Project,
            project_start_scrolled,
        ),
        Scene::app("project-loading", Launch::Project, project_loading),
        Scene::app("agents-0", Launch::Project, agents_none),
        Scene::app("agents-1", Launch::Project, agents_one),
        Scene::app("agents-many", Launch::Project, agents_many),
        Scene::app("agents-popover", Launch::Project, agents_popover),
        Scene::app("nav-states", Launch::Project, nav_states),
        Scene::app("nav-menu", Launch::Project, nav_menu),
        Scene::app("nav-renaming", Launch::Project, nav_renaming),
        Scene::app("panel", Launch::Project, panel),
        Scene::app("panel-rich", Launch::Project, panel_rich),
        Scene::app("panel-proposed", Launch::Project, panel_proposed),
        Scene::app("panel-failed", Launch::Project, panel_failed),
        Scene::app("panel-updated", Launch::Project, panel_updated),
        Scene::app("panel-empty", Launch::Project, panel_empty),
        Scene::app("panel-remove", Launch::Project, panel_remove),
        Scene::app("history", Launch::Project, history),
        Scene::app("history-big", Launch::Project, history_big),
        Scene::app("history-empty", Launch::Project, history_empty),
        Scene::app("history-confirm", Launch::Project, history_confirm),
        Scene::app("decisions", Launch::Project, decisions),
        Scene::app("decisions-empty", Launch::Project, decisions_empty),
    ]
}

/// A panel with headings, cards side by side, a list of checkboxes, text
/// fields and buttons: what a generated panel can hold.
const ARCHITECTURE: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["parts", "risks-title", "risks", "release"]},
  {"id": "parts", "component": "Row", "children": ["client", "store", "sync"]},
  {"id": "client", "component": "Card", "child": "client-col"},
  {"id": "client-col", "component": "Column", "children": ["client-t", "client-c", "client-b"]},
  {"id": "client-t", "component": "Text", "text": "Desktop client", "variant": "h2"},
  {"id": "client-c", "component": "Text", "text": "Tauri · TypeScript", "variant": "caption"},
  {"id": "client-b", "component": "Text", "text": "Plans, boards and the quick-add bar.", "variant": "body"},
  {"id": "store", "component": "Card", "child": "store-col"},
  {"id": "store-col", "component": "Column", "children": ["store-t", "store-c", "store-b"]},
  {"id": "store-t", "component": "Text", "text": "Local store", "variant": "h2"},
  {"id": "store-c", "component": "Text", "text": "SQLite · CRDT log", "variant": "caption"},
  {"id": "store-b", "component": "Text", "text": "Every edit lands here first, online or not.", "variant": "body"},
  {"id": "sync", "component": "Card", "child": "sync-col"},
  {"id": "sync-col", "component": "Column", "children": ["sync-t", "sync-c", "sync-b"]},
  {"id": "sync-t", "component": "Text", "text": "Sync relay", "variant": "h2"},
  {"id": "sync-c", "component": "Text", "text": "Rust · WebSocket", "variant": "caption"},
  {"id": "sync-b", "component": "Text", "text": "Forwards changes between teammates.", "variant": "body"},
  {"id": "risks-title", "component": "Text", "text": "Open risks", "variant": "h2"},
  {"id": "risks", "component": "List", "children": {"path": "/risks", "componentId": "risk"}},
  {"id": "risk", "component": "CheckBox", "label": {"path": "title"}, "value": {"path": "done"}},
  {"id": "release", "component": "Card", "child": "release-col"},
  {"id": "release-col", "component": "Column", "children": ["release-t", "release-c", "fields", "buttons"]},
  {"id": "release-t", "component": "Text", "text": "Next release", "variant": "h2"},
  {"id": "release-c", "component": "Text", "text": "Who ships it, and when.", "variant": "caption"},
  {"id": "fields", "component": "Row", "children": ["version", "owner"]},
  {"id": "version", "component": "TextField", "label": "Version", "value": {"path": "/version"}},
  {"id": "owner", "component": "TextField", "label": "Owner", "value": {"path": "/owner"}},
  {"id": "buttons", "component": "Row", "children": ["plan", "review"]},
  {"id": "plan", "component": "Button", "label": "Plan the release", "primary": true,
   "action": {"event": {"name": "plan", "context": {}}}},
  {"id": "review", "component": "Button", "label": "Ask for a review",
   "action": {"event": {"name": "review", "context": {}}}}
 ],
 "data": {"risks": [
   {"title": "Merge conflicts in long offline sessions", "done": false},
   {"title": "Clock skew between laptops", "done": true},
   {"title": "Relay outage during a release", "done": false}
 ], "version": "0.4.0", "owner": "Sam"}}"#;

/// A panel that has nothing to show yet.
const EMPTY_PANEL: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["items"]},
  {"id": "items", "component": "List", "children": {"path": "/items", "componentId": "item"}},
  {"id": "item", "component": "Text", "text": {"path": "title"}}
 ], "data": {"items": []}}"#;

/// The roadmap with one more goal, as agent work changes it.
const ROADMAP_UPDATED: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["title", "intro", "goals"]},
  {"id": "title", "component": "Text", "text": "Q4 goals", "variant": "h2"},
  {"id": "intro", "component": "Text", "text": "What Northstar ships this quarter, in priority order.", "variant": "caption"},
  {"id": "goals", "component": "List", "children": {"path": "/goals", "componentId": "goal"}},
  {"id": "goal", "component": "CheckBox", "label": {"path": "title"}, "value": {"path": "done"}}
 ],
 "data": {"goals": [
   {"title": "Offline editing for every plan", "done": true},
   {"title": "Share a plan with a link", "done": false},
   {"title": "Keyboard-first quick add", "done": false},
   {"title": "Comments on goals", "done": false}
 ]}}"#;

/// Northstar's panels, with the architecture panel drawn richly.
fn rich_workspace() -> WorkspaceManifest {
    let mut workspace = fixtures::workspace();
    workspace.views[1] = fixtures::view(
        "architecture",
        "Architecture",
        "How the desktop client, local store and sync fit together.",
        ARCHITECTURE,
        true,
    );
    workspace
}

/// Tasks: one waiting for review, one running with sub-agents, one applied.
fn tasks() -> Vec<polywright_core::task::TaskRecord> {
    let mut running = fixtures::task(
        "t2",
        "Write sync conflict tests",
        "tester",
        TaskStatus::Running {
            stage: Some("writing tests".to_string()),
        },
        5,
    );
    running.sub_agents = 2;
    vec![
        fixtures::finished_task("t1", "Add the quick-add bar", 30),
        running,
        quarters(),
    ]
}

/// A small task that landed a while ago.
fn quarters() -> polywright_core::task::TaskRecord {
    let mut record = fixtures::landed_task(
        "t3",
        "Name quarters Q1–Q4",
        200,
        &["src/roadmap/quarters.ts", "src/roadmap/Quarter.tsx"],
    );
    if let Some(result) = record.result.as_mut() {
        result.summary =
            "Named the roadmap's columns Q1 to Q4 and kept the old names as tooltips.".to_string();
    }
    record
}

/// What History lists: tasks that landed, one whose conflict is being
/// resolved, one that was undone and one that failed.
fn history_tasks() -> Vec<polywright_core::task::TaskRecord> {
    use polywright_core::task::{ChangedFile, FileChange, TaskDisposition, TaskRecord, TaskResult};
    let resolving = fixtures::conflicted_task(
        "t5",
        "Fix app preview panel path",
        12,
        TaskDisposition::Resolving,
        vec![fixtures::open_conflict(
            ".polywright/panels/app-preview/preview.html",
            None,
        )],
    );
    let undone = TaskRecord {
        disposition: TaskDisposition::Undone,
        ..fixtures::landed_task(
            "t6",
            "Rename the sync store",
            600,
            &["src-tauri/src/store.rs", "src-tauri/src/sync_store.rs"],
        )
    };
    let mut failed = fixtures::task(
        "t7",
        "Move plans to the new store",
        "coder",
        TaskStatus::Failed {
            message: "The migration tests failed.".to_string(),
        },
        90,
    );
    failed.result = Some(TaskResult {
        summary: "Moved the plans table, but two migration tests still fail.".to_string(),
        changed_files: vec![ChangedFile {
            path: "src-tauri/src/migrate.rs".to_string(),
            change: FileChange::Modified,
        }],
        ..TaskResult::default()
    });
    let mut tasks = self::tasks();
    tasks.extend([resolving, undone, failed]);
    tasks
}

/// What landed, newest first.
fn history_landed() -> Vec<polywright_core::landing::LandRecord> {
    let mut undone = fixtures::land_record(
        "t6",
        590,
        &["M src-tauri/src/store.rs", "D src-tauri/src/sync_store.rs"],
    );
    undone.undone = true;
    vec![
        fixtures::land_record("t5", 10, &["M src/app/preview.ts"]),
        fixtures::land_record(
            "t1",
            28,
            &["A src/roadmap/QuickAdd.tsx", "M src/roadmap/Roadmap.tsx"],
        ),
        fixtures::land_record(
            "t3",
            198,
            &["M src/roadmap/quarters.ts", "M src/roadmap/Quarter.tsx"],
        ),
        undone,
    ]
}

/// A project with panels, tasks and decisions.
fn full() -> Startup {
    Startup {
        workspace: rich_workspace(),
        decisions: fixtures::decisions(),
        tasks: tasks(),
        ..Startup::default()
    }
}

fn project_start(stage: &mut Stage) {
    common::answer(stage, full());
}

fn project_start_closed(stage: &mut Stage) {
    common::answer(stage, full());
    stage.click("Close the Project Agent");
}

/// Project start scrolled to its end: nothing hides behind the ask bar.
fn project_start_scrolled(stage: &mut Stage) {
    project_start_closed(stage);
    if let Some(files) = stage.harness.query_all_by_label("Files").next() {
        files.scroll_to_me();
    }
    stage.settle();
}

fn project_start_empty(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            config: Some(ProjectManifest::named("Northstar")),
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
}

fn project_loading(stage: &mut Stage) {
    stage.settle();
}

/// Northstar on its roadmap, nothing running.
fn agents_none(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            tasks: Vec::new(),
            ..full()
        },
    );
    stage.click("Close the Project Agent");
    stage.click("Roadmap");
}

/// The Project Agent taking a turn.
fn agents_one(stage: &mut Stage) {
    agents_none(stage);
    stage.emit(Event::TurnStarted {
        conversation: fixtures::conv(),
        turn: TurnId("turn-1".to_string()),
    });
    stage.settle();
}

/// The Project Agent's turn, two specialists and their sub-agents, busy
/// over the last minute.
fn agents_many(stage: &mut Stage) {
    common::answer(stage, full());
    stage.click("Close the Project Agent");
    stage.click("Roadmap");
    let mut investigator = fixtures::task(
        "t4",
        "Find why sync stalls",
        "investigator",
        TaskStatus::Running { stage: None },
        2,
    );
    investigator.sub_agents = 1;
    stage.emit(Event::TaskUpdated(Box::new(investigator)));
    stage.emit(Event::TurnStarted {
        conversation: fixtures::conv(),
        turn: TurnId("turn-1".to_string()),
    });
    let work = [
        (1, "Project Agent: thinking", ActivityKind::Agent),
        (2, "tester: Write sync conflict tests", ActivityKind::Agent),
        (3, "investigator: Find why sync stalls", ActivityKind::Agent),
        (4, "Scanning northstar", ActivityKind::Background),
    ];
    for (id, label, kind) in work {
        stage.emit(Event::ActivityStarted {
            id: ActivityId(id),
            label: label.to_string(),
            kind,
            cancellable: kind == ActivityKind::Agent,
        });
    }
    stage.emit(Event::ActivityUpdated {
        id: ActivityId(2),
        detail: "Writing tests for offline merges".to_string(),
    });
    busy_minute(stage);
}

/// A minute of agent actions, a few a second, so the sparkline has a shape.
fn busy_minute(stage: &mut Stage) {
    let start = stage.harness.ctx.input(|input| input.time) + 1.0;
    for second in 0..60u32 {
        let wave = (second as f32 / 6.0).sin().abs();
        let count = 1 + (wave * 6.0) as u32 + second / 12;
        stage.harness.input_mut().time = Some(start + f64::from(second));
        stage.emit(Event::Actions(count));
        stage.harness.step();
    }
    stage.settle();
}

fn agents_popover(stage: &mut Stage) {
    agents_many(stage);
    stage.click("6 agents");
}

/// Every nav state at once: Roadmap open, Architecture updated, Release
/// checklist being kept, Metrics failed to draw.
fn nav_states(stage: &mut Stage) {
    let mut workspace = rich_workspace();
    workspace.views.push(fixtures::view(
        "metrics",
        "Metrics",
        "Weekly active teams and sync health.",
        r#"{"components": []}"#,
        true,
    ));
    common::answer(
        stage,
        Startup {
            workspace: workspace.clone(),
            ..full()
        },
    );
    stage.click("Close the Project Agent");
    workspace.views[0].a2ui = ROADMAP_UPDATED.parse().expect("json");
    workspace.views[1].a2ui = ROADMAP_UPDATED.parse().expect("json");
    stage.emit(Event::Workspace(workspace));
    stage.settle();
    stage.click("Release checklist");
    stage.click("Keep it");
    stage.click("Roadmap");
}

/// A panel row's context menu.
fn nav_menu(stage: &mut Stage) {
    common::answer(stage, full());
    stage.click("Close the Project Agent");
    stage.click("Roadmap");
    let row = stage
        .harness
        .query_all_by_label("Architecture")
        .find(|node| node.accesskit_node().role() == Role::Tab);
    if let Some(row) = row {
        row.click_secondary();
    }
    stage.settle();
}

/// Renaming a panel in place.
fn nav_renaming(stage: &mut Stage) {
    nav_menu(stage);
    stage.click("Rename…");
    if let Some(field) = stage
        .harness
        .query_all_by_label("Rename Architecture")
        .next()
    {
        field.type_text(" map");
    }
    stage.settle();
}

fn panel(stage: &mut Stage) {
    common::answer(stage, full());
    stage.click("Close the Project Agent");
    stage.click("Roadmap");
}

fn panel_rich(stage: &mut Stage) {
    common::answer(stage, full());
    stage.click("Close the Project Agent");
    stage.click("Architecture");
}

fn panel_proposed(stage: &mut Stage) {
    common::answer(stage, full());
    stage.click("Release checklist");
}

fn panel_failed(stage: &mut Stage) {
    nav_states(stage);
    stage.click("Metrics");
}

/// The roadmap just after agent work added a goal.
fn panel_updated(stage: &mut Stage) {
    panel(stage);
    let mut workspace = rich_workspace();
    workspace.views[0].a2ui = ROADMAP_UPDATED.parse().expect("json");
    freeze(stage);
    stage.emit(Event::Workspace(workspace));
    stage.settle();
}

/// Stop the clock, so a cue that fades (such as "Updated just now") is
/// pictured as the user first sees it.
fn freeze(stage: &mut Stage) {
    let now = stage.harness.ctx.input(|input| input.time) + 0.25;
    stage.harness.input_mut().time = Some(now);
}

fn panel_empty(stage: &mut Stage) {
    let mut workspace = rich_workspace();
    workspace.views.push(fixtures::view(
        "feedback",
        "Feedback",
        "What teams said about each release.",
        EMPTY_PANEL,
        true,
    ));
    common::answer(
        stage,
        Startup {
            workspace,
            ..full()
        },
    );
    stage.click("Close the Project Agent");
    stage.click("Feedback");
}

/// Removing a panel from its "…" menu asks first.
fn panel_remove(stage: &mut Stage) {
    panel(stage);
    stage.click("Roadmap actions");
    stage.click("Remove panel");
}

/// History open on `tasks`, with what landed.
fn open_history(stage: &mut Stage, tasks: Vec<polywright_core::task::TaskRecord>) {
    common::answer(stage, Startup { tasks, ..full() });
    stage.click("Close the Project Agent");
    stage.click("History");
    stage.emit(Event::History(history_landed()));
    stage.settle();
}

fn history(stage: &mut Stage) {
    open_history(stage, history_tasks());
    stage.click("Add the quick-add bar");
    stage.emit(Event::Diff {
        task: TaskId("t1".to_string()),
        diff: Ok(fixtures::DIFF.to_string()),
    });
    stage.settle();
}

/// A long diff across several files.
fn big_diff() -> String {
    let mut diff = fixtures::DIFF.to_string();
    for file in ["src/sync/merge.ts", "src/sync/clock.ts"] {
        diff.push_str(&format!(
            "diff --git a/{file} b/{file}\n--- a/{file}\n+++ b/{file}\n@@ -10,40 +10,52 @@ export function merge(\n"
        ));
        for line in 0..40 {
            match line % 7 {
                0 => diff.push_str(&format!(
                    "-  const legacy{line} = applyLegacy(state, op);\n"
                )),
                1 | 2 => diff.push_str(&format!(
                    "+  const next{line} = applyCrdt(state, op, {{ clock: tick() }});\n"
                )),
                _ => diff.push_str(&format!("   state = settle(state, {line});\n")),
            }
        }
    }
    diff
}

fn history_big(stage: &mut Stage) {
    open_history(stage, history_tasks());
    stage.click("Add the quick-add bar");
    stage.emit(Event::Diff {
        task: TaskId("t1".to_string()),
        diff: Ok(big_diff()),
    });
    stage.settle();
}

fn history_empty(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            tasks: Vec::new(),
            ..full()
        },
    );
    stage.click("Close the Project Agent");
    stage.click("History");
    stage.emit(Event::History(Vec::new()));
    stage.settle();
}

/// Undo asks first.
fn history_confirm(stage: &mut Stage) {
    history(stage);
    stage.click("Undo…");
}

fn decisions(stage: &mut Stage) {
    let mut ledger = fixtures::decisions();
    ledger[2].status = polywright_core::decision::DecisionStatus::Pending;
    common::answer(
        stage,
        Startup {
            decisions: ledger,
            ..full()
        },
    );
    stage.click("Close the Project Agent");
    stage.click("Decisions");
}

fn decisions_empty(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage.click("Decisions");
}
