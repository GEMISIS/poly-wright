//! PolyWright's agents in Leviath: a task asking before it replaces the
//! installed copy of its agent, Settings › Advanced's list of them with its
//! confirmation, and the setup checklist's row for the ones waiting.

use polywright_core::Event;
use polywright_core::blueprints::{self, AgentBlueprint, BlueprintState};
use polywright_core::decision::Door;
use polywright_core::{TaskId, TaskStatus};
use polywright_ui::SettingsSection;

use super::common::{self, Startup};
use super::settings::{open, project, reveal};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("approval-agent-update", Launch::Project, agent_update),
        Scene::app("approval-agent-modified", Launch::Project, agent_modified),
        Scene::app("settings-advanced-agents", Launch::Project, advanced),
        Scene::app(
            "settings-advanced-agents-confirm",
            Launch::Project,
            advanced_confirm,
        ),
        Scene::app("settings-setup-agents", Launch::Project, checklist),
    ]
}

/// The prompt a task shows for the installed copy of its agent, in
/// `state`, with what changed, as the service words it.
fn prompt(state: BlueprintState, changes: &[String]) -> String {
    let choices = blueprints::choices(state, 3);
    let options: Vec<String> = choices.iter().map(|c| format!("- {}", c.label)).collect();
    format!(
        "{}\nOptions:\n{}\nApprove chooses \"{}\"",
        blueprints::question("Coder", state, changes),
        options.join("\n"),
        choices[0].label
    )
}

/// The coder's task, waiting on the question about its agent in `state`.
fn asking(stage: &mut Stage, state: BlueprintState, changes: &[String]) {
    let first = blueprints::question("Coder", state, changes);
    let record = fixtures::task(
        "t1",
        "Add the quick-add bar",
        "coder",
        TaskStatus::NeedsAttention {
            reason: first.lines().next().unwrap_or_default().to_string(),
        },
        2,
    );
    common::answer(
        stage,
        Startup {
            tasks: vec![record],
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.emit(Event::TaskNeedsInput {
        task: TaskId("t1".to_string()),
        interaction: blueprints::question_id("polywright-coder"),
        prompt: prompt(state, changes),
        door: Door::OneWay,
        options: blueprints::choices(state, 3),
        call: None,
    });
    stage.settle();
}

/// A newer coder ships: update the installed one?
fn agent_update(stage: &mut Stage) {
    let changes = vec![
        "Version 0.3.0 → 0.4.0.".to_string(),
        "plan: models muse-spark-1.3 → muse-spark-1.4, gpt-5.".to_string(),
        "review: prompts changed.".to_string(),
    ];
    asking(stage, BlueprintState::Outdated, &changes);
}

/// The coder in Leviath was edited there: replace it, or keep it?
fn agent_modified(stage: &mut Stage) {
    asking(stage, BlueprintState::Modified, &[]);
}

/// One agent's row.
fn agent(name: &str, label: &str, state: BlueprintState, kept: bool) -> AgentBlueprint {
    let installed = state != BlueprintState::Missing;
    AgentBlueprint {
        name: name.to_string(),
        agent: label.to_string(),
        state,
        kept,
        installed_version: installed.then(|| "0.3.0".to_string()),
        installed_digest: installed.then(|| format!("{name}-digest")),
        changes: match state {
            BlueprintState::Outdated => vec![
                "Version 0.3.0 → 0.4.0.".to_string(),
                "plan: effort low → medium.".to_string(),
            ],
            _ => Vec::new(),
        },
    }
}

/// Where the built-ins stand, a little of everything.
fn rows() -> Vec<AgentBlueprint> {
    vec![
        agent("polywright-coder", "Coder", BlueprintState::Outdated, false),
        agent(
            "polywright-investigator",
            "Investigator",
            BlueprintState::Current,
            false,
        ),
        agent(
            "polywright-scaffolder",
            "Project setup",
            BlueprintState::Current,
            false,
        ),
        agent(
            "polywright-panel-designer",
            "Panel designer",
            BlueprintState::Outdated,
            false,
        ),
        agent(
            "polywright-bug-filer",
            "Bug filer",
            BlueprintState::Modified,
            true,
        ),
        agent(
            "polywright-provider-scout",
            "Provider scout",
            BlueprintState::Missing,
            false,
        ),
    ]
}

/// Settings › Advanced, the agents checked, scrolled to them.
fn advanced(stage: &mut Stage) {
    project(stage, fixtures::ready_report());
    open(stage, SettingsSection::Advanced);
    stage.emit(Event::AgentBlueprints {
        rows: Ok(rows()),
        installed: None,
    });
    stage.settle();
    reveal(stage, "Update Coder");
}

/// The same, asking to confirm updating the coder.
fn advanced_confirm(stage: &mut Stage) {
    advanced(stage);
    stage.click("Update Coder");
}

/// The setup checklist, with the agents waiting on the user.
fn checklist(stage: &mut Stage) {
    project(stage, fixtures::ready_report());
    stage.emit(Event::AgentBlueprints {
        rows: Ok(rows()),
        installed: None,
    });
    stage.settle();
    open(stage, SettingsSection::Setup);
}
