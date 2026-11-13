//! The permission dialog: an agent asking for the user's OK, over the
//! project window, and the single-line rows that must never overflow
//! (the creator's own scenes are in `creator.rs`).

use eframe::egui::{self, Ui, accesskit::Role as A11y};
use polywright_core::decision::Door;
use polywright_core::task::TaskRecord;
use polywright_core::{Event, TaskId, TaskStatus};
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
        Scene::app("approval-rest", Launch::Project, shell),
        Scene::app("approval-allow-menu", Launch::Project, allow_menu),
        Scene::app("approval-deny-note", Launch::Project, deny_note),
        Scene::app(
            "approval-allow-all-confirm",
            Launch::Project,
            allow_all_confirm,
        ),
        Scene::app("approval-sending", Launch::Project, sent),
        Scene::app("approval-queue", Launch::Project, queue),
        Scene::app("approval-one-way", Launch::Project, one_way),
        Scene::app("permission-write", Launch::Project, write),
        Scene::app("approval-only-once", Launch::Project, only_once),
        Scene::app("approval-covers", Launch::Project, covers),
        Scene::app("approval-long-command", Launch::Project, long_command),
        Scene::app("taskcard-approval", Launch::Project, card_approval),
        Scene::app("taskcard-only-once", Launch::Project, card_only_once),
        Scene::app(
            "taskcard-auto-approved",
            Launch::Project,
            card_auto_approved,
        ),
        Scene {
            name: "progress-long-detail",
            kind: Kind::Ui(long_rows),
            shows_cut: false,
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
    asking_with(stage, requests, fixtures::approval_options);
}

/// [`asking`], each request offering the answers `options` gives.
fn asking_with(
    stage: &mut Stage,
    requests: Vec<(TaskRecord, String, Door)>,
    options: impl Fn() -> Vec<polywright_core::AnswerChoice>,
) {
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
            options: options(),
            call: None,
        });
    }
    stage.settle();
}

fn shell(stage: &mut Stage) {
    let record = waiting("t1", "Add the quick-add bar", "coder");
    let prompt = fixtures::shell_prompt(fixtures::SCAFFOLD_COMMAND);
    asking(stage, vec![(record, prompt, Door::OneWay)]);
}

/// A command whose program is a variable: Leviath keeps nothing of an
/// approval for longer, so it can only be allowed once, and says why.
fn only_once(stage: &mut Stage) {
    let record = waiting("t1", "Add the live view client", "coder");
    let prompt = fixtures::shell_prompt("T=/opt/engine/bin/engine; $T --version");
    asking_with(stage, vec![(record, prompt, Door::OneWay)], || {
        fixtures::leviath_approval_options(None)
    });
}

/// A command whose wider scopes name what they cover, with what a later
/// command still asks for.
fn covers(stage: &mut Stage) {
    let record = waiting("t1", "Add the quick-add bar", "coder");
    let prompt = fixtures::shell_prompt("npm test");
    asking_with(stage, vec![(record, prompt, Door::OneWay)], || {
        fixtures::leviath_approval_options(Some("npm test"))
    });
    stage.click("More ways to allow");
}

/// A setup command of many lines, far past the one line a summary keeps:
/// the dialog shows all of it in its scrolling well, the summary in the
/// request's own words above it.
fn long_command(stage: &mut Stage) {
    let record = waiting("t1", "Set up the project", "coder");
    let task = record.id.clone();
    common::answer(
        stage,
        Startup {
            tasks: vec![record],
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    let one_line = fixtures::LONG_COMMAND
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let summary: String = one_line.chars().take(200).collect();
    stage.emit(Event::TaskNeedsInput {
        interaction: "i_t1".to_string(),
        task,
        prompt: fixtures::shell_prompt(&format!("{summary}...")),
        door: Door::OneWay,
        options: fixtures::approval_options(),
        call: Some(polywright_core::ToolCall {
            name: "shell".to_string(),
            arguments: fixtures::LONG_COMMAND.to_string(),
        }),
    });
    stage.settle();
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

fn allow_menu(stage: &mut Stage) {
    shell(stage);
    stage.click("More ways to allow");
    stage.hover("Allow for the rest of this step");
}

fn allow_all_confirm(stage: &mut Stage) {
    shell(stage);
    stage.click("Allow everything from now on");
}

/// The drawer's card for a task asking to run a command, the dialog set
/// aside.
fn card_approval(stage: &mut Stage) {
    let record = waiting("t1", "Add the quick-add bar", "coder");
    common::answer(
        stage,
        Startup {
            messages: drawer_messages(),
            tasks: vec![record],
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.emit(Event::TaskNeedsInput {
        task: TaskId("t1".to_string()),
        interaction: "i_t1".to_string(),
        prompt: fixtures::shell_prompt("npm install hotkeys-js@3.13.7 --save-exact"),
        door: Door::OneWay,
        options: fixtures::approval_options(),
        call: None,
    });
    stage.settle();
    stage.click("Decide later");
}

/// The drawer's card for [`only_once`], the dialog set aside.
fn card_only_once(stage: &mut Stage) {
    let record = waiting("t1", "Add the live view client", "coder");
    common::answer(
        stage,
        Startup {
            messages: drawer_messages(),
            tasks: vec![record],
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.emit(Event::TaskNeedsInput {
        task: TaskId("t1".to_string()),
        interaction: "i_t1".to_string(),
        prompt: fixtures::shell_prompt("T=/opt/engine/bin/engine; $T --version"),
        door: Door::OneWay,
        options: fixtures::leviath_approval_options(None),
        call: None,
    });
    stage.settle();
    stage.click("Decide later");
}

/// The drawer's card for a task whose calls were allowed without asking.
fn card_auto_approved(stage: &mut Stage) {
    let mut record = fixtures::task(
        "t1",
        "Add the quick-add bar",
        "coder",
        TaskStatus::Running {
            stage: Some("Running the unit tests".to_string()),
        },
        6,
    );
    record.auto_approved = vec![
        "shell: npm install hotkeys-js@3.13.7 --save-exact".to_string(),
        "shell: npx vitest run src/roadmap".to_string(),
        "shell: npm run build".to_string(),
    ];
    common::answer(
        stage,
        Startup {
            messages: drawer_messages(),
            tasks: vec![record],
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
}

/// The conversation that handed the quick-add bar to the coder.
fn drawer_messages() -> Vec<polywright_core::conversation::Message> {
    use polywright_core::conversation::{MessageContent, Role};
    vec![
        fixtures::text(Role::User, "Add a quick-add bar to the roadmap.", 10),
        fixtures::text(
            Role::Agent,
            "I’ve handed the quick-add bar to the coder.",
            9,
        ),
        fixtures::message(
            Role::System,
            MessageContent::TaskStarted {
                task: TaskId("t1".to_string()),
                specialist: "coder".to_string(),
                title: "Add the quick-add bar".to_string(),
            },
            9,
        ),
    ]
}

fn deny_note(stage: &mut Stage) {
    shell(stage);
    stage.click("More ways to deny");
    stage.click("Deny and tell it why");
    stage.type_into(
        A11y::MultilineTextInput,
        "Why not",
        "Don’t install Playwright yet. Run the unit tests and the build only.",
    );
}

fn sent(stage: &mut Stage) {
    shell(stage);
    stage.click("Allow once");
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
    ProgressRow::new("Set up the project", ProgressState::Waiting)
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
