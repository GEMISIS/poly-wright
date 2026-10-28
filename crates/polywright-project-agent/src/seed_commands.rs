//! Setup's `command` items: what the project runs, made items before the
//! panel designer starts, so its panels' Run buttons have commands to name.
//!
//! The commands come from three places, in this order: the project map's
//! workflows (each with its stage), the slice plan's checks (stage
//! `check`), and the commands the project's jobs run (each named after its
//! job). Each is read without a shell ([`workflow::from_text`]); one that
//! needs a shell is left out. The same command (folder and argv) is one
//! item, however many places give it, and an item there is already (the
//! same command, or the same id) is left as it is: seeding never changes a
//! command the user made or edited. Nothing is ever run here: a command
//! runs only from a press of its Run button, behind its approvals.
//!
//! The designer is told the command items there are ([`commands_text`]),
//! and the gap review finds a job's command's item by its text
//! ([`command_for`]).

use polywright_backend::tools::SlicePlanned;
use polywright_context::store::OnDuplicate;
use polywright_context::{Actor, Envelope, Mutation, Origin};
use polywright_core::command::{CommandSpec, workflow};
use polywright_core::kind::COMMAND;
use polywright_core::project_map::ProjectMap;

use crate::service::Service;

/// What the designer is told of the commands there are, before the list.
pub(crate) const COMMANDS_LEAD: &str = "Command items a Run button can run (`ctl.run` with \
    `command: <key>`):";

/// A command item there is: its key and what it declares.
pub(crate) type Known = (String, CommandSpec);

/// What a command runs, to tell two apart: its folder and argv.
fn runs(spec: &CommandSpec) -> (Option<&str>, &[String]) {
    (spec.cwd.as_deref(), spec.argv.as_slice())
}

/// The commands to seed, as `(stage, text)`: the map's workflows, the
/// slice's checks, then the jobs' commands named after their jobs.
pub(crate) fn sources(
    map: &ProjectMap,
    plan: Option<&SlicePlanned>,
    jobs: &[(String, Vec<String>)],
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = map
        .workflows
        .iter()
        .map(|workflow| (workflow.stage.clone(), workflow.command.clone()))
        .collect();
    let checks = plan.into_iter().flat_map(|plan| &plan.checks);
    out.extend(checks.map(|check| ("check".to_owned(), check.clone())));
    for (job, commands) in jobs {
        out.extend(commands.iter().map(|text| (job.clone(), text.clone())));
    }
    out
}

/// The command items to make from `sources`, beside the `existing` ones:
/// each `(id, spec)`, one per command, none for a command there is, each
/// id new.
pub(crate) fn planned(
    sources: &[(String, String)],
    existing: &[Known],
) -> Vec<(String, CommandSpec)> {
    let mut made: Vec<(String, CommandSpec)> = Vec::new();
    for (stage, text) in sources {
        let Some(spec) = workflow::from_text(stage, text) else {
            tracing::debug!(%text, "a project command needs a shell, so it is not an item");
            continue;
        };
        let known = existing.iter().map(|(_, spec)| spec);
        if known
            .chain(made.iter().map(|(_, spec)| spec))
            .any(|have| runs(have) == runs(&spec))
        {
            continue;
        }
        let taken = |id: &str| {
            existing
                .iter()
                .any(|(key, _)| key == &format!("{COMMAND}/{id}"))
                || made.iter().any(|(known, _)| known == id)
        };
        let base = workflow::slug(stage, &spec.argv);
        let mut id = base.clone();
        let mut n = 2;
        while taken(&id) {
            id = format!("{base}-{n}");
            n += 1;
        }
        made.push((id, spec));
    }
    made
}

/// The key of the item among `known` that runs the command `text`, if one
/// does.
pub(crate) fn command_for(text: &str, known: &[Known]) -> Option<String> {
    let parsed = workflow::parse(text)?;
    known
        .iter()
        .find(|(_, spec)| spec.argv == parsed.argv && spec.cwd.as_deref() == parsed.cwd.as_deref())
        .map(|(key, _)| key.clone())
}

/// What the designer is told of `known`: a line each, `None` for none.
pub(crate) fn commands_text(known: &[Known]) -> Option<String> {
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
            format!(
                "- {key} ({}): `{}`{folder} [{}]",
                spec.label(),
                spec.argv.join(" "),
                spec.category.as_str()
            )
        })
        .collect();
    Some(format!("{COMMANDS_LEAD}\n{}", lines.join("\n")))
}

impl Service {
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

    /// Make the command items the project's workflows, its slice's checks
    /// and its jobs name that aren't items yet: the keys made.
    pub(crate) fn seed_commands(&self) -> Vec<String> {
        let plan = self
            .creation_record()
            .and_then(|record| record.slice)
            .and_then(|slice| serde_json::from_value::<SlicePlanned>(slice).ok());
        let jobs = self.store.load_jobs().ok().flatten().unwrap_or_default();
        let jobs: Vec<(String, Vec<String>)> = jobs
            .jobs
            .into_iter()
            .map(|job| (job.title, job.commands))
            .collect();
        let sources = sources(&self.project_map(), plan.as_ref(), &jobs);
        let creates = planned(&sources, &self.command_items())
            .into_iter()
            .map(|(id, spec)| {
                let create = Mutation::CreateItem {
                    kind: COMMAND.to_owned(),
                    id: Some(id),
                    fields: spec.to_fields(),
                };
                // Told apart by what they run already, not by their names.
                Envelope::new(create, Actor::System, Origin::System)
                    .on_duplicate(OnDuplicate::CreateAnyway)
            })
            .collect();
        let (made, refused): (Vec<_>, Vec<_>) = self
            .model()
            .apply_all(creates)
            .into_iter()
            .partition(Result::is_ok);
        tracing::debug!(?refused, "the project's commands, made items");
        made.into_iter()
            .filter_map(Result::ok)
            .flat_map(|applied| applied.created)
            .collect()
    }
}

#[cfg(test)]
mod tests;
