//! The permission dialog: an agent asking for the user's OK, over the
//! project window, and the single-line rows that must never overflow
//! (the creator's own scenes are in `creator.rs`).

use eframe::egui::{self, Ui, accesskit::Role as A11y};
use polywright_core::decision::Door;
use polywright_core::task::TaskRecord;
use polywright_core::{Event, TaskStatus};
use polywright_ui::theme::{Tone, space};
use polywright_ui::widgets::{
    NavItem, NavState, ProgressRow, ProgressState, key_value, nav_row, progress_row, tag,
};

use super::common::{self, Startup};
use super::{Kind, Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The permission scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("permission-shell", Launch::Project, shell),
        Scene::app("permission-write", Launch::Project, write),
        Scene::app("permission-one-way", Launch::Project, one_way),
        Scene::app("permission-queue", Launch::Project, queue),
        Scene::app("permission-deny-note", Launch::Project, deny_note),
        Scene::app("permission-sent", Launch::Project, sent),
        Scene {
            name: "progress-long-detail",
            kind: Kind::Ui(long_rows),
        },
    ]
}

/// A task by `specialist`, waiting for the user.
fn waiting(id: &str, title: &str, specialist: &str) -> TaskRecord {
    fixtures::task(
        id,
        title,
        specialist,
        TaskStatus::NeedsAttention {
            reason: "Waiting for approval to run a tool".to_string(),
        },
        4,
    )
}

/// The workspace with `tasks`, each asking `prompt` behind `door`.
fn asking(stage: &mut Stage, requests: Vec<(TaskRecord, String, Door)>) {
    common::answer(
        stage,
        Startup {
            tasks: requests.iter().map(|(record, ..)| record.clone()).collect(),
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    for (record, prompt, door) in requests {
        stage.emit(Event::TaskNeedsInput {
            interaction: format!("i_{}", record.id.0),
            task: record.id,
            prompt,
            door,
        });
    }
    stage.settle();
}

fn shell(stage: &mut Stage) {
    let record = waiting("t1", "Add the quick-add bar", "coder");
    let prompt = fixtures::shell_prompt(fixtures::SCAFFOLD_COMMAND);
    asking(stage, vec![(record, prompt, Door::OneWay)]);
}

fn write(stage: &mut Stage) {
    let record = waiting("t1", "Add the quick-add bar", "coder");
    let prompt = fixtures::tool_prompt("write_file", "src/roadmap/QuickAdd.tsx");
    asking(stage, vec![(record, prompt, Door::TwoWay)]);
}

fn one_way(stage: &mut Stage) {
    let record = waiting("t1", "Replace the sync stub", "release-engineer");
    let prompt = format!(
        "I need to replace the stubbed sync with the CRDT merge before the tests can pass.\n{}",
        fixtures::tool_prompt("edit_file", "src-tauri/src/sync.rs")
    );
    asking(stage, vec![(record, prompt, Door::OneWay)]);
}

fn queue(stage: &mut Stage) {
    asking(
        stage,
        vec![
            (
                waiting("t1", "Add the quick-add bar", "coder"),
                fixtures::shell_prompt("npm install hotkeys-js@3.13.7 --save-exact"),
                Door::OneWay,
            ),
            (
                waiting("t2", "Check the roadmap store", "investigator"),
                fixtures::shell_prompt("npx vitest run src/roadmap --reporter=verbose"),
                Door::TwoWay,
            ),
            (
                waiting("t3", "Write the release notes", "release-notes"),
                fixtures::tool_prompt("write_file", "docs/release-notes/0.4.0.md"),
                Door::TwoWay,
            ),
        ],
    );
}

fn deny_note(stage: &mut Stage) {
    shell(stage);
    stage.click("Tell it why");
    stage.type_into(
        A11y::MultilineTextInput,
        "Why not",
        "Don’t install Playwright yet. Run the unit tests and the build only.",
    );
}

fn sent(stage: &mut Stage) {
    shell(stage);
    stage.click("Allow");
    stage.drain_commands();
}

/// Single-line rows fed text far too long for them, in a narrow column.
fn long_rows(ui: &mut Ui) {
    ui.allocate_ui(egui::vec2(560.0, ui.available_height()), rows);
}

/// The rows themselves.
fn rows(ui: &mut Ui) {
    let command = fixtures::SCAFFOLD_COMMAND;
    let prompt = fixtures::shell_prompt(command);
    progress_row(ui, "Save project configuration", ProgressState::Done, None);
    progress_row(
        ui,
        "Set up version control",
        ProgressState::Running,
        Some(&prompt),
    );
    ProgressRow::new("Scaffold the project", ProgressState::Waiting)
        .detail(Some("Waiting for your OK"))
        .action("Review")
        .show(ui);
    progress_row(
        ui,
        "Generate the workspace panels for every part of the roadmap the team plans in",
        ProgressState::Failed,
        Some("model call timed out after 120 s\nretrying with a smaller context"),
    );
    ui.add_space(space::S16);
    key_value(
        ui,
        "Working folder",
        "/Users/sam/Projects/clients/acme/northstar/.polywright/tasks/t_scaffold",
        Tone::Neutral,
    );
    key_value(ui, "Last command", command, Tone::Info);
    ui.add_space(space::S16);
    ui.allocate_ui(egui::vec2(260.0, 40.0), |ui| {
        nav_row(
            ui,
            NavItem {
                label: "Roadmap",
                badge: Some("12 goals · 4 blocked · 3 waiting on design review"),
                state: NavState::Updated,
                ..NavItem::default()
            },
        );
    });
    ui.add_space(space::S16);
    ui.allocate_ui(egui::vec2(300.0, 24.0), |ui| {
        tag(ui, command, Tone::Warning);
    });
}
