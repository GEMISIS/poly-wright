//! The project's `command` items: what it runs, which the Project Agent
//! is told in its `commands` context with the panels whose Run buttons run
//! each ([`commands_text`]), so asked to build, run or test the project it
//! points at the button. Nothing is ever run here: a command runs only
//! from a press of its Run button, behind its approvals.
//!
//! The retired panel designer had them made from the project's jobs and
//! workflows just before it started; nothing makes them that way now.

use std::collections::BTreeMap;

use polywright_core::command::CommandSpec;
use polywright_core::kind::COMMAND;
use polywright_core::project_map::ProjectMap;

use crate::service::Service;

/// What the Project Agent is told of the commands there are, before the
/// list.
pub(crate) const COMMANDS_LEAD: &str = "Command items a Run button can run (`ctl.run` with \
    `command: <key>`):";

/// A command item there is: its key and what it declares.
pub(crate) type Known = (String, CommandSpec);

/// Every command text the project gives, as `(stage, text)`: the map's
/// workflows, then the jobs' commands named after their jobs.
pub(crate) fn sources(map: &ProjectMap, jobs: &[(String, Vec<String>)]) -> Vec<(String, String)> {
    let mut out = workflows(map);
    for (job, commands) in jobs {
        out.extend(commands.iter().map(|text| (job.clone(), text.clone())));
    }
    out
}

/// The map's workflows, as `(stage, text)`.
fn workflows(map: &ProjectMap) -> Vec<(String, String)> {
    map.workflows
        .iter()
        .map(|workflow| (workflow.stage.clone(), workflow.command.clone()))
        .collect()
}

/// What the Project Agent is told of `known`: a line
/// each, with the panels whose Run buttons run it, by `on` (each item's
/// key to its panels, [`crate::panel_files::run_buttons`]); `None` for none.
pub(crate) fn commands_text(known: &[Known], on: &BTreeMap<String, Vec<String>>) -> Option<String> {
    if known.is_empty() {
        return None;
    }
    let lines: Vec<String> = known
        .iter()
        .map(|(key, spec)| {
            let folder = spec
                .cwd
                .as_ref()
                .map_or_else(String::new, |cwd| format!(" in {cwd}"));
            let panels = match on.get(key) {
                Some(panels) => format!("its button is on {}", panels.join(", ")),
                None => "on no panel yet".to_owned(),
            };
            format!(
                "- {key} ({}): `{}`{folder} [{}], {panels}",
                spec.label(),
                spec.argv.join(" "),
                spec.category.as_str()
            )
        })
        .collect();
    Some(format!("{COMMANDS_LEAD}\n{}", lines.join("\n")))
}

impl Service {
    /// What the project's command items run and which panels' buttons run
    /// them ([`commands_text`]); `None` when it has none.
    pub(crate) fn commands_input(&self) -> Option<String> {
        // The panels are read only when there is something to say.
        let known = self.command_items();
        if known.is_empty() {
            return None;
        }
        commands_text(
            &known,
            &crate::panel_files::run_buttons(&self.button_panels()),
        )
    }

    /// The panels whose Run buttons count now, each with its file's text:
    /// the panels' files as they read now ([`crate::panel_files::project_panels`]),
    /// less any the panel host lists as failed (it did not parse, or its
    /// check found problems), which the window cannot show. With no host
    /// started (`polywright chat`) nothing is listed, so every panel that
    /// reads counts. The one reading of both the `commands` context and
    /// run_job, so the two never disagree; it starts no host and runs no
    /// check.
    pub(crate) fn button_panels(&self) -> Vec<(panel_spec::spec::PanelSpec, String)> {
        let failed: Vec<String> = crate::panel_host::lock(&self.panels.hosted)
            .values()
            .filter(|hosted| hosted.failed())
            .map(|hosted| hosted.id.clone())
            .collect();
        crate::panel_files::project_panels(&self.project.root)
            .into_iter()
            .filter(|(spec, _)| !failed.contains(&spec.panel_id))
            .collect()
    }

    /// The project's command items, each with what it declares; one whose
    /// fields declare nothing runnable is left out.
    pub(crate) fn command_items(&self) -> Vec<Known> {
        let items = self.model().backend().load_all_items().unwrap_or_default();
        items
            .into_iter()
            .filter(|item| item.kind.as_str() == COMMAND)
            .filter_map(|item| {
                let spec = CommandSpec::from_fields(&item.fields).ok()?;
                Some((item.key().to_string(), spec))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
