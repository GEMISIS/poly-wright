//! Advanced's "PolyWright's agents in Leviath": where each built-in agent
//! stands in Leviath, read only when the user asks (Check), with a button
//! that installs, updates or replaces each one. Replacing what is installed
//! is a one-way door, so it is confirmed first, and the worker replaces only
//! the revision the user saw.

use eframe::egui::{self, Ui};
use polywright_core::Command;
use polywright_core::blueprints::{AgentBlueprint, BlueprintState, replace_confirm};

use super::{ProjectCtx, group, row, row_divider};
use crate::model::setup::AgentsInLeviath;
use crate::theme::{Text, Tone, colors};
use crate::views::Confirm;
use crate::widgets::{self, Button, Size};

/// What the group and its first row are called.
pub(crate) const AGENTS: &str = "PolyWright’s agents in Leviath";

/// What the first row is called.
pub(crate) const BUILT_IN: &str = "Built-in agents";

/// What the first row says it is for.
pub(crate) const AGENTS_NOTE: &str = "PolyWright installs each of its agents into Leviath the \
    first time it runs, and asks before it replaces one.";

/// What the group says with no project open.
pub(crate) const NO_PROJECT: &str = "Open a project to see PolyWright’s agents in Leviath.";

/// The first row's status, and its tone: how many are up to date, once
/// checked.
pub(crate) fn summary(agents: &AgentsInLeviath) -> (String, Tone) {
    match (&agents.rows, agents.current()) {
        (_, Some((current, all))) if current == all => {
            ("All up to date".to_string(), Tone::Success)
        }
        (_, Some((current, all))) => (format!("{current} of {all} up to date"), Tone::Warning),
        (Some(Err(_)), None) => ("Couldn’t check".to_string(), Tone::Warning),
        _ => ("Not checked".to_string(), Tone::Neutral),
    }
}

/// What an agent's row says under its name: where it stands, its version
/// in Leviath, and what an update changes.
pub(crate) fn row_note(agent: &AgentBlueprint) -> String {
    let mut words = agent.status();
    if let Some(version) = agent.installed_version.as_deref().filter(|v| !v.is_empty()) {
        words.push_str(&format!(" · {version} in Leviath"));
    }
    for change in &agent.changes {
        words.push_str(&format!("\n{change}"));
    }
    words
}

/// Draw the group, for the open project's service.
pub(crate) fn show(ui: &mut Ui, project: Option<&mut ProjectCtx<'_, '_>>) {
    let p = colors(ui);
    group(ui, Some(AGENTS), |ui| {
        let Some(project) = project else {
            say(ui, NO_PROJECT);
            return;
        };
        let agents = &project.setup.agents;
        let (word, tone) = summary(agents);
        let mut check = false;
        row(ui, BUILT_IN, Some(AGENTS_NOTE), |ui| {
            let label = match agents.rows {
                None => "Check",
                Some(_) => "Check again",
            };
            check = Button::ghost(label)
                .size(Size::Small)
                .loading(agents.checking)
                .name(format!("{label}: {AGENTS}"))
                .show(ui)
                .clicked();
            ui.label(Text::Mono.color(word, p.tone(tone)));
        });
        if check {
            project.out.outbox.push(Command::CheckAgentBlueprints);
        }
        let outdated: Vec<AgentBlueprint> = agents.outdated().into_iter().cloned().collect();
        if outdated.len() > 1 {
            row_divider(ui);
            update_all(ui, &outdated, project);
        }
        match project.setup.agents.rows.clone() {
            Some(Ok(rows)) => {
                for agent in rows {
                    row_divider(ui);
                    agent_row(ui, &agent, project);
                }
            }
            Some(Err(why)) => {
                row_divider(ui);
                say(ui, &why);
            }
            None => {}
        }
    });
}

/// What the row that updates every out-of-date agent at once is called.
pub(crate) const UPDATE_ALL: &str = "Update all";

/// The row that updates every one of `outdated` at once, each at the
/// revision shown, once the user confirms it.
fn update_all(ui: &mut Ui, outdated: &[AgentBlueprint], project: &mut ProjectCtx<'_, '_>) {
    let note = format!(
        "{} of PolyWright’s agents have a newer version.",
        outdated.len()
    );
    let mut confirmed = false;
    row(ui, UPDATE_ALL, Some(&note), |ui| {
        let ui_state = &mut *project.ui_state;
        let step = Confirm::UpdateAllAgents;
        let button = Button::secondary(UPDATE_ALL)
            .size(Size::Small)
            .name(format!("{UPDATE_ALL}: {AGENTS}"))
            .show(ui);
        if button.clicked() {
            ui_state.confirm = Some(step.clone());
        }
        let was_open = ui_state.confirm.as_ref() == Some(&step);
        let mut open = was_open;
        let title = format!("Update {} agents?", outdated.len());
        let names: Vec<&str> = outdated.iter().map(|a| a.agent.as_str()).collect();
        let body = format!(
            "This replaces the copies of {} installed in Leviath with PolyWright’s newer \
             versions. Runs already started keep the ones they started with.",
            names.join(", ")
        );
        let ask = widgets::Confirm {
            title: &title,
            body: &body,
            confirm: UPDATE_ALL,
            destructive: false,
        };
        confirmed = widgets::confirm_popover(&button, &mut open, ask) == Some(true);
        if was_open && !open {
            ui_state.confirm = None;
        }
    });
    if confirmed {
        let commands = outdated.iter().map(install_command);
        project.out.outbox.extend(commands);
    }
}

/// One agent's row: its name, where it stands, and its button.
fn agent_row(ui: &mut Ui, agent: &AgentBlueprint, project: &mut ProjectCtx<'_, '_>) {
    let p = colors(ui);
    let note = row_note(agent);
    let mut command = None;
    row(ui, &agent.agent, Some(&note), |ui| {
        let installing = project.setup.agents.installing.contains(&agent.name);
        match agent.state.action() {
            Some(action) if agent.state.overwrites() => {
                command = replace(ui, agent, action, installing, project);
            }
            Some(action) => {
                let install = Button::secondary(action)
                    .size(Size::Small)
                    .loading(installing)
                    .name(format!("{action} {}", agent.agent));
                if install.show(ui).clicked() && !installing {
                    command = Some(install_command(agent));
                }
            }
            None => {
                let text = Text::Callout.color(agent.state.words(), p.tone(Tone::Success));
                ui.label(text);
            }
        }
    });
    if let Some(command) = command {
        project.out.outbox.push(command);
    }
}

/// The command that brings `agent` up to date, pinned to the revision
/// shown.
pub(crate) fn install_command(agent: &AgentBlueprint) -> Command {
    Command::InstallAgentBlueprint {
        name: agent.name.clone(),
        installed: agent.installed_digest.clone(),
    }
}

/// Update or Replace, which replaces what is installed once the user
/// confirms it.
fn replace(
    ui: &mut Ui,
    agent: &AgentBlueprint,
    action: &str,
    installing: bool,
    project: &mut ProjectCtx<'_, '_>,
) -> Option<Command> {
    let ui_state = &mut *project.ui_state;
    let step = Confirm::ReplaceAgent(agent.name.clone());
    let button = Button::secondary(action)
        .size(Size::Small)
        .loading(installing)
        .name(format!("{action} {}", agent.agent))
        .show(ui);
    if button.clicked() && !installing {
        ui_state.confirm = Some(step.clone());
    }
    let was_open = ui_state.confirm.as_ref() == Some(&step);
    let mut open = was_open;
    let title = format!("{action} the {} agent?", agent.agent);
    let body = replace_confirm(&agent.agent, agent.state);
    let ask = widgets::Confirm {
        title: &title,
        body: &body,
        confirm: action,
        destructive: agent.state != BlueprintState::Outdated,
    };
    let answer = widgets::confirm_popover(&button, &mut open, ask);
    if was_open && !open {
        ui_state.confirm = None;
    }
    (answer == Some(true)).then(|| install_command(agent))
}

/// Text with a row's padding, wrapped, in the secondary color.
fn say(ui: &mut Ui, text: &str) {
    super::advanced::inset(ui, |ui| {
        let p = colors(ui);
        ui.add(egui::Label::new(Text::Callout.color(text, p.text_secondary)).wrap());
    });
}
