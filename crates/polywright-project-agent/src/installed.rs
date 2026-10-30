//! The programs a task's agent can run, called the way PolyWright's own
//! runner calls them.
//!
//! An agent's shell runs in Leviath's daemon, with the daemon's `PATH`, and
//! a spawn sets no environment of its own. Live run 13's coder was told to
//! verify with a project command naming the engine bare; the engine was an
//! app bundle on no `PATH`, so each call said `command not found`, the
//! coder's discovery wrote that the engine was absent, and the game never
//! ran, while the panel runner, which looks in the install folders too,
//! would have run it.
//!
//! So every task is told, in its `project` input, how this machine calls
//! each program the project names ([`Service::programs_words`]): bare when
//! it is on `PATH`, by its full path when it is installed elsewhere
//! ([`programs::shell_word`]), or that it is not installed. The programs
//! are the ones the project names, never a list of PolyWright's own: the
//! first word of each command its map, its slice's checks, its jobs and
//! its command items run, and of each tool its manifest lists. And each
//! command a task is told to run calls its program that way
//! ([`Service::callable`]).

use polywright_backend::tools::SlicePlanned;
use polywright_core::programs;

use crate::service::Service;
use crate::tasks::Launch;

/// The input the words join.
const PROJECT: &str = "project";

/// What leads the list.
pub(crate) const PROGRAMS_LEAD: &str = "Programs this project names, as a shell here calls \
    them (PolyWright found each the way its own Run buttons do: on PATH, then where the \
    platform installs programs). Call each exactly as written: a program installed off PATH \
    is not found by its bare name or by `command -v`, so check it by its path (`test -x \
    <path>`):";

impl Service {
    /// The programs the project names, each once, in the order first named,
    /// each with whether a command runs it: the first word of each command
    /// the project runs, then of each tool its manifest lists, lowercased.
    pub(crate) fn named_programs(&self) -> Vec<(String, bool)> {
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
        let sources = crate::seed_commands::sources(&self.project_map(), plan.as_ref(), &jobs);
        let commands = sources
            .iter()
            .filter_map(|(_, text)| programs::program_of(text).map(str::to_owned));
        let items = self
            .command_items()
            .into_iter()
            .filter_map(|(_, spec)| spec.argv.first().cloned())
            .filter(|program| programs::program_of(program) == Some(program.as_str()));
        let tools = self.manifest().map(|manifest| manifest.tools);
        let tools = tools.into_iter().flatten().filter_map(|tool| {
            let first = tool.split_whitespace().next()?.to_lowercase();
            (programs::program_of(&first) == Some(first.as_str())).then_some(first)
        });
        let commanded = commands.chain(items).map(|program| (program, true));
        let mut named: Vec<(String, bool)> = Vec::new();
        for (program, run) in commanded.chain(tools.map(|tool| (tool, false))) {
            if !named
                .iter()
                .any(|(have, _)| have.eq_ignore_ascii_case(&program))
            {
                named.push((program, run));
            }
        }
        named
    }

    /// How a shell here calls each program the project names, a line each:
    /// `- zebra: '/Applications/Zebra.app/Contents/MacOS/Zebra' (not on
    /// PATH)`, `- make: make`, or, for one a command runs, that it isn't
    /// installed; a manifest tool that is no program here (a language's
    /// name) is left out. Empty when the project names none.
    pub(crate) fn programs_words(&self) -> String {
        let (path, folders) = (&self.surroundings.path, &self.surroundings.apps);
        let lines: Vec<String> = self
            .named_programs()
            .into_iter()
            .filter_map(
                |(program, run)| match programs::shell_word(&program, path, folders) {
                    Some(word) if word == program => Some(format!("- {program}: {word}")),
                    Some(word) => Some(format!("- {program}: {word} (not on PATH)")),
                    None => run.then(|| format!("- {program}: not installed here")),
                },
            )
            .collect();
        match lines.is_empty() {
            true => String::new(),
            false => format!("{PROGRAMS_LEAD}\n{}", lines.join("\n")),
        }
    }

    /// `command` as a task's shell runs it here ([`programs::callable`]).
    pub(crate) fn callable(&self, command: &str) -> String {
        programs::callable(command, &self.surroundings.path, &self.surroundings.apps)
    }

    /// Tell `launch`'s task how a shell here calls the programs the project
    /// names, after its `project` input, when it has one.
    pub(crate) fn programs_input(&self, launch: &mut Launch) {
        let Some((_, project)) = launch.context.iter_mut().find(|(name, _)| name == PROJECT) else {
            return;
        };
        let words = self.programs_words();
        if !words.is_empty() {
            project.push_str(&format!("\n\n{words}"));
        }
    }
}

#[cfg(test)]
mod tests;
