//! `polywright setup`: what PolyWright needs, and what is missing, printed
//! without opening a window.
//!
//! It asks the service for its [`SetupReport`] as the window's Check again
//! does ([`Command::CheckSetup`]): running it is the user's own gesture, so
//! a Leviath that can serve is also given any key only PolyWright's own
//! item keeps. The service answers at once with what is cheap to
//! learn, Leviath not checked yet, and again once it has checked Leviath;
//! the command prints the checked report. The human form says what to do
//! about each missing piece. `--json` prints one object, the report's fields
//! between the project's and the version (`git_note` and `model_override`
//! only when there is one; without a `model_override`, PolyWright picks the
//! model for each job):
//!
//! ```json
//! {
//!   "name": "todo-web",
//!   "root": "/home/me/todo-web",
//!   "backend": { "state": "ready", "version": "lev 0.6.4" },
//!   "model_override": "openai/gpt-4.1",
//!   "project_state": false,
//!   "git_repo": false,
//!   "show_version_control": true,
//!   "git_note": "inside the repository at /home/me",
//!   "autonomy": "balanced",
//!   "autonomy_from_project": false,
//!   "default_autonomy": "balanced",
//!   "run_without_asking": false,
//!   "panel_storage": "committed",
//!   "commit_landed": false,
//!   "connected": false,
//!   "providers": [],
//!   "default_provider": "openrouter",
//!   "specialists": [],
//!   "agents": [{ "name": "polywright-coder", "state": "current", "kept": false }],
//!   "polywright_version": "0.1.0"
//! }
//! ```
//!
//! `agents` is where each built-in agent's blueprint stands in Leviath
//! (`missing`, `current`, `outdated`, `modified` or `foreign`, and whether
//! the user chose to keep the installed copy); it is left out when Leviath
//! does not keep blueprints. `setup` reads it each time it runs, which is the
//! user's own gesture, and changes nothing.
//!
//! **The JSON format is unstable before 1.0.**

use std::io::Write;

use anyhow::Context;
use polywright_core::blueprints::{AgentBlueprint, BlueprintState};
use polywright_core::decision::AutonomyLevel;
use polywright_core::providers;
use polywright_core::setup::{
    BackendStatus, KeyOrigin, ProviderCredential, ProviderReport, SetupReport,
};
use polywright_core::worker::NoticeLevel;
use polywright_core::{Command, Event, Project, Subject, WorkerLink};
use serde::Serialize;

use crate::headless::{self, Listener};

/// Ask the service on `link` for its setup report and write it to `out`, as
/// text or, with `json`, as [`SetupJson`]. Notices the service sends on the
/// way go to `err`.
pub fn run(
    project: &Project,
    json: bool,
    link: &WorkerLink,
    wait: &dyn Fn(),
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> anyhow::Result<()> {
    headless::send(link, Command::CheckSetup)?;
    let report = await_report(link, wait, err, true)?;
    headless::send(link, Command::CheckAgentBlueprints)?;
    let agents = await_agents(link, wait)?;
    let text = if json {
        render_json(project, &report, agents.as_deref())
    } else {
        render_human(project, &report, agents.as_deref().unwrap_or_default())
    };
    headless::write_text(out, &text)
}

/// Wait for where each built-in agent's blueprint stands: `None` when
/// Leviath does not keep blueprints, or they could not be read.
fn await_agents(link: &WorkerLink, wait: &dyn Fn()) -> anyhow::Result<Option<Vec<AgentBlueprint>>> {
    let mut waiting = AgentsWait { rows: None };
    headless::pump(link, wait, &mut waiting)?;
    Ok(waiting.rows.and_then(Result::ok))
}

struct AgentsWait {
    rows: Option<Result<Vec<AgentBlueprint>, String>>,
}

impl Listener for AgentsWait {
    fn event(&mut self, event: Event) -> anyhow::Result<()> {
        if let Event::AgentBlueprints {
            rows,
            installed: None,
        } = event
        {
            self.rows = Some(rows);
        }
        Ok(())
    }

    fn between(&mut self) -> anyhow::Result<()> {
        Ok(())
    }

    fn done(&self) -> bool {
        self.rows.is_some()
    }
}

/// Wait for the service's next [`Event::Setup`] and return its report,
/// whether or not Leviath was checked for it: what follows a settings
/// change, such as storing a key, which never checks Leviath again.
///
/// An informational or warning notice that arrives first is written to
/// `err` as one line; an error notice, or a refused settings command, ends
/// the wait with its text.
pub fn await_setup(
    link: &WorkerLink,
    wait: &dyn Fn(),
    err: &mut dyn Write,
) -> anyhow::Result<SetupReport> {
    await_report(link, wait, err, false)
}

/// Wait for a setup report with Leviath checked, as [`await_setup`] does
/// otherwise: what follows [`Command::LoadSetup`].
pub fn await_checked(
    link: &WorkerLink,
    wait: &dyn Fn(),
    err: &mut dyn Write,
) -> anyhow::Result<SetupReport> {
    await_report(link, wait, err, true)
}

/// Wait for a setup report, as [`await_setup`] does. When `checked`, a
/// report whose Leviath status is still [`BackendStatus::Unknown`] is passed
/// over for the next one, which the service sends once it has checked.
fn await_report(
    link: &WorkerLink,
    wait: &dyn Fn(),
    err: &mut dyn Write,
    checked: bool,
) -> anyhow::Result<SetupReport> {
    let mut waiting = SetupWait {
        report: None,
        reports: 0,
        checked,
        err,
    };
    headless::pump(link, wait, &mut waiting)?;
    waiting.report.context(headless::SERVICE_STOPPED)
}

struct SetupWait<'a> {
    report: Option<SetupReport>,
    /// How many reports arrived.
    reports: usize,
    /// Whether the wait is for a report with Leviath checked.
    checked: bool,
    err: &'a mut dyn Write,
}

impl Listener for SetupWait<'_> {
    fn event(&mut self, event: Event) -> anyhow::Result<()> {
        match event {
            Event::Setup(report) => {
                self.report = Some(report);
                self.reports += 1;
            }
            Event::Refused {
                subject: Subject::Settings | Subject::Provider(_),
                message,
            } => anyhow::bail!("{message}"),
            Event::Notice {
                level: NoticeLevel::Error,
                text,
            } => anyhow::bail!("{text}"),
            Event::Notice { level, text } => {
                let line = format!("{}: {text}\n", headless::notice_prefix(level));
                headless::write_text(self.err, &line)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn between(&mut self) -> anyhow::Result<()> {
        Ok(())
    }

    /// Over at the first report, or with `checked`, at the first one with
    /// Leviath checked. A second report always ends it: the service checks
    /// once per request, so one that still says Unknown is its answer.
    fn done(&self) -> bool {
        match &self.report {
            None => false,
            Some(report) => {
                !self.checked || report.backend != BackendStatus::Unknown || self.reports > 1
            }
        }
    }
}

/// The `--json` document. Unstable before 1.0.
#[derive(Debug, Serialize)]
pub struct SetupJson<'a> {
    /// The project's display name.
    pub name: &'a str,
    /// The project's canonical path, with anything that is not valid Unicode
    /// replaced by U+FFFD.
    pub root: String,
    /// The report.
    #[serde(flatten)]
    pub setup: &'a SetupReport,
    /// Where each built-in agent's blueprint stands in Leviath; left out
    /// when Leviath does not keep blueprints.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agents: Option<Vec<AgentJson>>,
    /// The version of PolyWright that wrote this document.
    pub polywright_version: &'static str,
}

/// One built-in agent's blueprint in the `--json` document.
#[derive(Debug, Serialize)]
pub struct AgentJson {
    /// The name its blueprint is installed under, such as `polywright-coder`.
    pub name: String,
    /// Where the installed copy stands.
    pub state: BlueprintState,
    /// Whether the user chose to keep the installed copy as it is.
    pub kept: bool,
}

/// `report` for `project` as pretty-printed JSON, ending with a newline,
/// with where each agent stands in `agents`, when Leviath says.
pub fn render_json(
    project: &Project,
    report: &SetupReport,
    agents: Option<&[AgentBlueprint]>,
) -> String {
    let document = SetupJson {
        name: &project.name,
        root: project.root.to_string_lossy().into_owned(),
        setup: report,
        agents: agents.map(|rows| {
            rows.iter()
                .map(|row| AgentJson {
                    name: row.name.clone(),
                    state: row.state,
                    kept: row.kept,
                })
                .collect()
        }),
        polywright_version: env!("CARGO_PKG_VERSION"),
    };
    let mut text = serde_json::to_string_pretty(&document)
        .expect("a setup report holds only strings, booleans and enums");
    text.push('\n');
    text
}

/// `report` for `project` as text for a person, with a line for each of
/// `agents` that is not current.
pub fn render_human(project: &Project, report: &SetupReport, agents: &[AgentBlueprint]) -> String {
    format!(
        "{name}\n  path:     {root}\n{lines}{agents}",
        name = project.name,
        root = project.root.display(),
        lines = lines(report),
        agents = agent_lines(agents),
    )
}

/// A line for each of `agents` that wants a look: one with an update, or
/// one changed outside PolyWright, saying whether the user kept it. An agent
/// that is current, or not installed yet (it installs itself the first time
/// it runs), has none.
pub fn agent_lines(agents: &[AgentBlueprint]) -> String {
    agents
        .iter()
        .filter(|row| row.state.overwrites())
        .map(|row| {
            let words = row.state.words();
            let (first, rest) = words.split_at(1);
            let kept = if row.kept { " (kept)" } else { "" };
            format!(
                "  Agent:    {}: {}{rest}{kept}\n",
                row.agent,
                first.to_lowercase()
            )
        })
        .collect()
}

/// One line per thing PolyWright needs, each saying what to do when it is
/// missing. Shared with `polywright chat`.
pub fn lines(report: &SetupReport) -> String {
    let state = if report.project_state {
        "kept in .polywright/"
    } else {
        "not kept yet; conversations stay in memory until you agree to .polywright/"
    };
    format!(
        "{key}  Leviath:  {backend}\n{providers}  Model:    {model}\n  Git:      {git}\n  State:    \
         {state}\n  Autonomy: {autonomy}\n{commands}",
        key = connection_line(report.connected),
        backend = backend_text(&report.backend),
        providers = provider_lines(report),
        model = model_text(report),
        git = git_text(report),
        autonomy = autonomy_text(report),
        commands = commands_line(report),
    )
}

/// The model the Project Agent uses: the one the user chose, or PolyWright's
/// pick.
fn model_text(report: &SetupReport) -> &str {
    report
        .model_override
        .as_deref()
        .unwrap_or("chosen by PolyWright")
}

/// A line flagging that agents run commands without asking, when they do;
/// nothing otherwise.
fn commands_line(report: &SetupReport) -> &'static str {
    if report.run_without_asking {
        "  Commands: run without asking (risky: a mistaken command runs too; turn it off in \
         Settings > Decisions & autonomy)\n"
    } else {
        ""
    }
}

/// A line per provider the report shows (a hidden one never gets one):
/// whether it is connected, whether the Project Agent runs on it, and
/// whether specialists can use it.
fn provider_lines(report: &SetupReport) -> String {
    report
        .providers
        .iter()
        .map(|row| {
            let default = match row.is_default {
                true => "; the Project Agent runs on it",
                false => "",
            };
            format!(
                "  Provider: {}, {}{default}{}\n",
                row.name,
                credential_text(&row.state),
                specialists_text(report, row)
            )
        })
        .collect()
}

/// Whether a provider is connected, in words.
fn credential_text(state: &ProviderCredential) -> String {
    match state {
        ProviderCredential::Missing { .. } => "not connected".to_string(),
        ProviderCredential::Key { origin } => {
            format!("connected (key in {})", origin_text(origin))
        }
        ProviderCredential::Grant { account, plan } => {
            let account = account
                .as_ref()
                .map(|account| format!(" as {account}"))
                .unwrap_or_default();
            let plan = plan
                .as_ref()
                .map(|plan| format!(" ({plan})"))
                .unwrap_or_default();
            format!("signed in{account}{plan}")
        }
        ProviderCredential::StoreUnavailable { detail } => {
            format!("unknown: the credential store didn't answer ({detail})")
        }
    }
}

/// Whether specialists can use `row`'s provider, in words: nothing when
/// Leviath was not asked, or it is not set up there.
fn specialists_text(report: &SetupReport, row: &ProviderReport) -> String {
    if row.is_ready_for_specialists {
        return "; specialists can use it".to_string();
    }
    let left_out = report
        .specialists
        .iter()
        .find(|standing| standing.provider == row.id)
        .and_then(|standing| standing.standing.left_out());
    match left_out {
        Some([]) => "; specialists can't use it yet (the window can add it)".to_string(),
        Some(preference) => format!(
            "; specialists can't use it yet; Leviath sends them to {} (the window can add it \
             after them)",
            preference.join(", ")
        ),
        None => String::new(),
    }
}

/// What the git line adds for a folder that isn't a repository: tasks land
/// without one, and History undoes each.
const GIT_OPTIONAL: &str =
    "optional: tasks land without it and History undoes each (the window can create one)";

/// Whether the project is its own git repository; that it is optional if
/// not.
fn git_text(report: &SetupReport) -> String {
    match (report.git_repo, &report.git_note) {
        (true, _) => "a git repository".to_string(),
        (false, Some(note)) => format!("not a git repository of its own ({note}); {GIT_OPTIONAL}"),
        (false, None) => format!("not a git repository; {GIT_OPTIONAL}"),
    }
}

/// The autonomy level in effect, and where it comes from.
fn autonomy_text(report: &SetupReport) -> String {
    let from = if report.autonomy_from_project {
        "this project's own level"
    } else {
        "your default"
    };
    format!("{} ({from})", autonomy_name(report.autonomy))
}

/// An autonomy level's name, as the window's settings show it.
pub fn autonomy_name(level: AutonomyLevel) -> &'static str {
    match level {
        AutonomyLevel::GuideMe => "Guide me",
        AutonomyLevel::Balanced => "Balanced",
        AutonomyLevel::Autonomous => "Autonomous",
    }
}

/// Whether any model is connected, hidden providers included, without
/// naming one; how to connect one when none is.
fn connection_line(connected: bool) -> String {
    match connected {
        true => "  Models:   connected\n".to_string(),
        false => format!(
            "  Models:   not connected; {} Or store a key with `polywright key [--provider ID] \
             < FILE`\n",
            providers::connect_sentence()
        ),
    }
}

/// Where a key was found, in words.
pub fn origin_text(origin: &KeyOrigin) -> String {
    match origin {
        KeyOrigin::LeviathKeychain => "Leviath's keychain item".to_string(),
        KeyOrigin::LeviathFile => "Leviath's credentials file".to_string(),
        KeyOrigin::PolyWrightKeychain => "PolyWright's keychain item".to_string(),
        KeyOrigin::Environment(name) => format!("the environment variable {name}"),
    }
}

/// Leviath's state, and what to do about it. Shared with `polywright chat`,
/// which shows the checked state when it arrives.
pub fn backend_text(status: &BackendStatus) -> String {
    match status {
        BackendStatus::Unknown => "checking...".to_string(),
        BackendStatus::Ready { version } => format!("ready ({version})"),
        BackendStatus::NotInstalled { hint } => format!("not installed; {hint}"),
        BackendStatus::NeedsAttention { problem, remedy } => {
            format!("needs attention: {problem}; {remedy}")
        }
        BackendStatus::NeedsProvider { problem, remedy } => {
            format!("needs a provider: {problem} {remedy}")
        }
    }
}

#[cfg(test)]
#[path = "setup_tests.rs"]
mod tests;
