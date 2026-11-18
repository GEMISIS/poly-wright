//! Setup's `command` items: what the project runs, made items before the
//! panel designer starts, so its panels' Run buttons have commands to name.
//!
//! The commands come from two places, in this order: the commands the
//! project's jobs run, and the project map's workflows (each with its
//! stage). A job's commands are the steps of one action, in the order one
//! press runs them, so a job makes one item, titled by the job: its last
//! line, with the lines before it as its `before` steps. Only when a step
//! runs in another folder or with other variables than the last line does
//! each line of the job make an item of its own. Each line is read
//! without a shell ([`workflow::from_text`]); one that joins commands
//! with `&&` is those steps, in order (a README's
//! `cmake -S . -B build && cmake --build build` was once refused whole).
//! Two kinds are refused, and the user and the designer are told which
//! and why ([`refused_text`]): one that needs a shell (a job with such a
//! step makes no item), and a program's bare name alone that no run could
//! start ([`lone_refusal`]: `run` is no program; `cmake` is one, but the
//! deriver is told never to give a tool alone that only prints how to use
//! it). A program named by its path is made even when it isn't there:
//! what a build makes (`./build/game`) is there once the build ran, and
//! its button says so until then.
//!
//! What an item runs, as its last line or as a step, is never made again:
//! a workflow that is a job's step makes no item, nor does one an item
//! there is runs already. Two items never share a title, and an item there
//! is already is left as it is: seeding never changes a command the user
//! made or edited. Nothing is ever run here: a command runs only from a
//! press of its Run button, behind its approvals.
//!
//! The designer, and the Project Agent in its `commands` context, are
//! told the command items there are and the panels whose buttons run each
//! ([`commands_text`]), so asked to build, run or test the project the
//! agent points at the button; the gap review finds a job's command's item
//! by any of its lines ([`command_for`]).
//!
//! Setting up, the items are made from the jobs just before the panel
//! designer starts, and the jobs of a project with a scaffold are worked
//! out once the scaffold is in ([`crate::setup_flow`]): live run 9's jobs,
//! worked out on an empty tree, named no line, so no item was made.

use std::collections::BTreeMap;

use polywright_context::store::OnDuplicate;
use polywright_context::{Actor, Envelope, Mutation, Origin};
use polywright_core::command::{CommandCategory, CommandSpec, workflow};
use polywright_core::kind::COMMAND;
use polywright_core::project_map::ProjectMap;

use crate::service::Service;

/// What the designer is told of the commands there are, before the list.
pub(crate) const COMMANDS_LEAD: &str = "Command items a Run button can run (`ctl.run` with \
    `command: <key>`):";

/// A command item there is: its key and what it declares.
pub(crate) type Known = (String, CommandSpec);

/// Why a run of a command could not start ([`Service::cannot_start`]),
/// `None` when it could.
pub(crate) type CannotStart<'a> = &'a dyn Fn(&CommandSpec) -> Option<String>;

/// What a command runs, to tell two apart: its folder and argv.
fn runs(spec: &CommandSpec) -> (Option<&str>, &[String]) {
    (spec.cwd.as_deref(), spec.argv.as_slice())
}

/// Whether `item` runs what `spec` runs: as its own argv, or as one of
/// its steps before it, in the same folder.
fn runs_it(item: &CommandSpec, spec: &CommandSpec) -> bool {
    runs(item) == runs(spec) || (item.cwd == spec.cwd && item.before.contains(&spec.argv))
}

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

/// Why a command that needs a shell is not made an item.
pub(crate) const NEEDS_A_SHELL: &str = "it needs a shell (a pipe, `;` or `||`, a redirect \
    or a variable), and commands run without one";

/// What the designer and the user are told of the commands not made,
/// before the list.
pub(crate) const REFUSED_LEAD: &str = "Commands not made, so no Run button runs them:";

/// A command seeding did not make an item, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refused {
    /// The stage or job that gave it.
    pub(crate) stage: String,
    /// Its text, as given.
    pub(crate) text: String,
    /// Why, in words.
    pub(crate) why: String,
}

/// What seeding plans: the command items to make, each `(id, spec)`, and
/// the commands it refused.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Plan {
    /// The items to make.
    pub(crate) made: Vec<(String, CommandSpec)>,
    /// The commands not made, and why.
    pub(crate) refused: Vec<Refused>,
}

/// Why `spec`, given as `text` by `stage`, is refused when it is a
/// program's bare name alone that a run could not start (`cannot_start`
/// says so): no program by that name was found, and a script of the
/// project is named by its path. `None` when it is more than one word,
/// could start, or is named by its path already: a program a build makes
/// isn't there until the build ran.
pub(crate) fn lone_refusal(
    stage: &str,
    text: &str,
    spec: &CommandSpec,
    cannot_start: CannotStart<'_>,
) -> Option<Refused> {
    let [program] = spec.argv.as_slice() else {
        return None;
    };
    if program.contains('/') {
        return None;
    }
    cannot_start(spec)?;
    Some(Refused {
        stage: stage.to_owned(),
        text: text.to_owned(),
        why: format!(
            "no program called `{program}` was found on this computer, and a script of the \
             project is named by its path (`./{program}`)"
        ),
    })
}

/// The command items the job `job` makes of its `lines`, and what it
/// refused: one item, its last line with the lines before it as its
/// steps, unless a step runs in another folder or with other variables,
/// when each line is an item of its own. A line that needs a shell
/// refuses the whole job, as does a program's name alone a run could not
/// start ([`lone_refusal`]) among one item's steps.
fn job_commands(
    job: &str,
    lines: &[String],
    cannot_start: CannotStart<'_>,
) -> (Vec<CommandSpec>, Vec<Refused>) {
    let mut parsed: Vec<(&String, CommandSpec)> = Vec::new();
    for line in lines {
        match workflow::from_text(job, line) {
            Some(spec) => parsed.push((line, spec)),
            None => {
                let refused = Refused {
                    stage: job.to_owned(),
                    text: line.clone(),
                    why: NEEDS_A_SHELL.to_owned(),
                };
                return (Vec::new(), vec![refused]);
            }
        }
    }
    let Some(((_, last), steps)) = parsed.split_last() else {
        return (Vec::new(), Vec::new());
    };
    let lone: Vec<Refused> = parsed
        .iter()
        .filter_map(|(line, spec)| lone_refusal(job, line, spec, cannot_start))
        .collect();
    let together = steps
        .iter()
        .all(|(_, step)| step.cwd == last.cwd && step.env == last.env);
    if !together {
        let made = parsed
            .iter()
            .filter(|(line, _)| !lone.iter().any(|refused| refused.text == **line))
            .map(|(_, spec)| spec.clone())
            .collect();
        return (made, lone);
    }
    if !lone.is_empty() {
        return (Vec::new(), lone);
    }
    // A line that joins commands with `&&` gives each as a step.
    let mut spec = last.clone();
    spec.before = steps
        .iter()
        .flat_map(|(_, step)| step.before.iter().chain([&step.argv]))
        .chain(&last.before)
        .cloned()
        .collect();
    (vec![spec], Vec::new())
}

/// The command items to make from the project's `jobs` (each a title and
/// the lines one press runs) and its map's `workflows`, beside the
/// `existing` ones: one per job ([`job_commands`]) and one per workflow,
/// none for a command an item runs already (as its own or as a step), each
/// id new and each title its own. A job's item comes before a workflow's,
/// so one that carries steps wins over a workflow of its last line. What
/// is refused (it needs a shell, or names a program no run could start,
/// as `cannot_start` says) is said once, and only when no item runs it.
pub(crate) fn planned(
    jobs: &[(String, Vec<String>)],
    workflows: &[(String, String)],
    existing: &[Known],
    cannot_start: CannotStart<'_>,
) -> Plan {
    let mut wanted: Vec<(&str, CommandSpec)> = Vec::new();
    let mut pending: Vec<Refused> = Vec::new();
    for (job, lines) in jobs {
        let (specs, refused) = job_commands(job, lines, cannot_start);
        wanted.extend(specs.into_iter().map(|spec| (job.as_str(), spec)));
        pending.extend(refused);
    }
    for (stage, text) in workflows {
        let Some(spec) = workflow::from_text(stage, text) else {
            pending.push(Refused {
                stage: stage.clone(),
                text: text.clone(),
                why: NEEDS_A_SHELL.to_owned(),
            });
            continue;
        };
        match lone_refusal(stage, text, &spec, cannot_start) {
            Some(refused) => pending.push(refused),
            None => wanted.push((stage.as_str(), spec)),
        }
    }
    let mut made: Vec<(String, CommandSpec)> = Vec::new();
    for (stage, spec) in wanted {
        if covered(&spec, existing, &made) {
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
    let mut refused: Vec<Refused> = Vec::new();
    for refusal in pending {
        let runs_already = workflow::from_text(&refusal.stage, &refusal.text)
            .is_some_and(|spec| covered(&spec, existing, &made));
        let said = refused.iter().any(|known| known.text == refusal.text);
        if !runs_already && !said {
            refused.push(refusal);
        }
    }
    told_apart(&mut made, existing);
    named_once(&mut made, existing);
    let mut all = workflows.to_vec();
    for (job, lines) in jobs {
        all.extend(lines.iter().map(|line| (job.clone(), line.clone())));
    }
    prepared_first(&mut made, &all);
    Plan { made, refused }
}

/// Whether an item `existing` or `made` runs what `spec` runs
/// ([`runs_it`]).
fn covered(spec: &CommandSpec, existing: &[Known], made: &[(String, CommandSpec)]) -> bool {
    existing
        .iter()
        .chain(made.iter())
        .any(|(_, item)| runs_it(item, spec))
}

/// Give each of `made` whose title a command before it has (one
/// `existing`, or one made earlier), whatever the case, a number after
/// it ("Build 2"): two commands never share a name, even when what they
/// run reads alike ([`told_apart`] tells most apart by their words).
fn named_once(made: &mut [(String, CommandSpec)], existing: &[Known]) {
    let mut taken: Vec<String> = existing
        .iter()
        .map(|(_, spec)| spec.label().to_lowercase())
        .collect();
    for (_, spec) in made.iter_mut() {
        let base = spec.label();
        let mut title = base.clone();
        let mut n = 2;
        while taken.contains(&title.to_lowercase()) {
            title = format!("{base} {n}");
            n += 1;
        }
        taken.push(title.to_lowercase());
        spec.title = title;
    }
}

/// What the designer and the user are told of the commands `refused`: a
/// line each, with the job or stage that gave it and why; `None` for none.
pub(crate) fn refused_text(refused: &[Refused]) -> Option<String> {
    if refused.is_empty() {
        return None;
    }
    let lines: Vec<String> = refused
        .iter()
        .map(|refused| {
            let from = match refused.stage.trim() {
                "" => String::new(),
                stage => format!(" (from {stage})"),
            };
            format!("- `{}`{from}: {}.", refused.text.trim(), refused.why)
        })
        .collect();
    Some(format!("{REFUSED_LEAD}\n{}", lines.join("\n")))
}

/// The stages whose commands prepare a project for the rest (importing
/// its assets, installing what it needs, generating code), in any case.
pub(crate) const PREPARE_STAGES: [&str; 6] = [
    "import", "prepare", "setup", "install", "generate", "codegen",
];

/// Give each of `made` that checks or runs the project (a `check` or
/// `run` command) what the project's evidence says prepares it, from
/// `sources`: each command of a prepare stage ([`PREPARE_STAGES`]), in
/// order, runs before it in the same press, then its own steps. Live run
/// 13's Playtest ran on a project whose art was never imported, said `No
/// loader found` and exited 0.
fn prepared_first(made: &mut [(String, CommandSpec)], sources: &[(String, String)]) {
    let preparing: Vec<workflow::Steps> = sources
        .iter()
        .filter(|(stage, _)| PREPARE_STAGES.contains(&stage.trim().to_lowercase().as_str()))
        .filter_map(|(_, text)| workflow::parse_steps(text))
        .collect();
    // A step runs in its command's folder with its variables: one with its
    // own can't run before another.
    let prepares: Vec<Vec<String>> = preparing
        .iter()
        .filter(|steps| steps.last.cwd.is_none() && steps.last.env.is_empty())
        .flat_map(|steps| steps.before.iter().chain([&steps.last.argv]))
        .cloned()
        .collect();
    let checks = made.iter_mut().filter(|(_, spec)| {
        let prepares_itself = preparing
            .iter()
            .any(|steps| steps.last.argv == spec.argv && steps.last.cwd == spec.cwd);
        matches!(spec.category, CommandCategory::Check | CommandCategory::Run) && !prepares_itself
    });
    for (_, spec) in checks {
        let own = std::mem::take(&mut spec.before);
        let mut steps: Vec<Vec<String>> = prepares
            .iter()
            .filter(|step| !own.contains(step))
            .cloned()
            .collect();
        steps.extend(own);
        spec.before = steps;
    }
}

/// Give each of `made` whose title another command has (of `made`, or
/// one `existing`) a title that says what it runs: its stage's title, then
/// its program and the words before its first flag (`cargo test`), and
/// the words of its own the others of that title don't all have
/// (`--quit-after 180`). Live run 13's two checks were both "Check",
/// their buttons "Run check" and "Run check 2". An existing command keeps
/// its title: seeding never changes a command there is.
fn told_apart(made: &mut [(String, CommandSpec)], existing: &[Known]) {
    let titles: Vec<Option<String>> = made
        .iter()
        .map(|(_, spec)| {
            let others: Vec<&CommandSpec> = existing
                .iter()
                .chain(made.iter())
                .map(|(_, other)| other)
                .filter(|other| other.title == spec.title && other.argv != spec.argv)
                .collect();
            (!others.is_empty()).then(|| what_it_runs(spec, &others))
        })
        .collect();
    for ((_, spec), title) in made.iter_mut().zip(titles) {
        if let Some(runs) = title {
            spec.title = format!("{}: {runs}", spec.title);
        }
    }
}

/// What `spec` runs, as told apart from `others`: its program and the
/// words before its first flag, then its words not every one of `others`
/// has.
fn what_it_runs(spec: &CommandSpec, others: &[&CommandSpec]) -> String {
    let head = spec
        .argv
        .iter()
        .enumerate()
        .take_while(|(at, word)| *at == 0 || !word.starts_with('-'))
        .count();
    let program = |word: &String| word.rsplit('/').next().unwrap_or(word).to_owned();
    let mut words: Vec<String> = spec.argv[..head].iter().map(program).collect();
    let own = spec.argv[head..]
        .iter()
        .filter(|word| !others.iter().all(|other| other.argv.contains(word)));
    words.extend(own.cloned());
    words.join(" ")
}

/// The key of the item among `known` that runs the command `text`, as
/// its own or as one of its steps, if one does.
pub(crate) fn command_for(text: &str, known: &[Known]) -> Option<String> {
    let spec = workflow::from_text("", text)?;
    known
        .iter()
        .find(|(_, item)| runs_it(item, &spec))
        .map(|(key, _)| key.clone())
}

/// What the designer and the Project Agent are told of `known`: a line
/// each, with the panels whose Run buttons run it, by `on` (each item's
/// key to its panels, [`crate::gaps::run_buttons`]); `None` for none.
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
        commands_text(&known, &crate::gaps::run_buttons(&self.button_panels()))
    }

    /// The panels whose Run buttons count now, each with its file's text:
    /// the panels' files as they read now ([`crate::gaps::project_panels`]),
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
        crate::gaps::project_panels(&self.project.root)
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

    /// Make the command items the project's jobs and its workflows name
    /// that aren't items yet: the keys made, and the commands refused. The
    /// user is told of those refused in a notice ([`refused_text`]), once:
    /// again only when what was refused changed.
    pub(crate) fn seed_commands(&self) -> (Vec<String>, Vec<Refused>) {
        let jobs = self.store.load_jobs().ok().flatten().unwrap_or_default();
        let jobs: Vec<(String, Vec<String>)> = jobs
            .jobs
            .into_iter()
            .map(|job| (job.title, job.commands))
            .collect();
        let workflows = workflows(&self.project_map());
        let cannot_start = |spec: &CommandSpec| self.cannot_start(spec);
        let plan = planned(&jobs, &workflows, &self.command_items(), &cannot_start);
        let text = refused_text(&plan.refused);
        let new = {
            let mut state = self.state();
            let new = text.is_some() && state.refused_told != text;
            state.refused_told.clone_from(&text);
            new
        };
        if let (true, Some(text)) = (new, text) {
            self.warn(text);
        }
        let creates = plan
            .made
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
        let made = made
            .into_iter()
            .filter_map(Result::ok)
            .flat_map(|applied| applied.created)
            .collect();
        (made, plan.refused)
    }
}

#[cfg(test)]
mod tests;
