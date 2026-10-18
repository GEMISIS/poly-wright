//! `polywright setup`: what PolyWright needs, and what is missing, printed
//! without opening a window.
//!
//! It asks the service for its [`SetupReport`], exactly as the window does
//! on its first frame. The human form says what to do about each missing
//! piece. `--json` prints one object, the report's fields between the
//! project's and the version:
//!
//! ```json
//! {
//!   "name": "todo-web",
//!   "root": "/home/me/todo-web",
//!   "credentials": { "source": "leviath", "found": null, "detail": "..." },
//!   "backend": { "state": "ready", "version": "lev 0.6.4" },
//!   "model": "muse-spark-1.3",
//!   "project_state": false,
//!   "git_repo": true,
//!   "polywright_version": "0.1.0"
//! }
//! ```
//!
//! **The JSON format is unstable before 1.0.**

use std::io::Write;

use anyhow::Context;
use polywright_core::settings::CredentialSource;
use polywright_core::setup::{BackendStatus, CredentialStatus, KeyOrigin, SetupReport};
use polywright_core::worker::NoticeLevel;
use polywright_core::{Command, Event, Project, WorkerLink};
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
    headless::send(link, Command::LoadSetup)?;
    let report = await_setup(link, wait, err)?;
    let text = if json {
        render_json(project, &report)
    } else {
        render_human(project, &report)
    };
    headless::write_text(out, &text)
}

/// Wait for the service's next [`Event::Setup`] and return its report.
///
/// An informational or warning notice that arrives first is written to
/// `err` as one line; an error notice ends the wait with its text.
pub fn await_setup(
    link: &WorkerLink,
    wait: &dyn Fn(),
    err: &mut dyn Write,
) -> anyhow::Result<SetupReport> {
    let mut waiting = SetupWait { report: None, err };
    headless::pump(link, wait, &mut waiting)?;
    waiting.report.context(headless::SERVICE_STOPPED)
}

struct SetupWait<'a> {
    report: Option<SetupReport>,
    err: &'a mut dyn Write,
}

impl Listener for SetupWait<'_> {
    fn event(&mut self, event: Event) -> anyhow::Result<()> {
        match event {
            Event::Setup(report) => self.report = Some(report),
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

    fn done(&self) -> bool {
        self.report.is_some()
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
    /// The version of PolyWright that wrote this document.
    pub polywright_version: &'static str,
}

/// `report` for `project` as pretty-printed JSON, ending with a newline.
pub fn render_json(project: &Project, report: &SetupReport) -> String {
    let document = SetupJson {
        name: &project.name,
        root: project.root.to_string_lossy().into_owned(),
        setup: report,
        polywright_version: env!("CARGO_PKG_VERSION"),
    };
    let mut text = serde_json::to_string_pretty(&document)
        .expect("a setup report holds only strings, booleans and enums");
    text.push('\n');
    text
}

/// `report` for `project` as text for a person.
pub fn render_human(project: &Project, report: &SetupReport) -> String {
    format!(
        "{name}\n  path:     {root}\n{lines}",
        name = project.name,
        root = project.root.display(),
        lines = lines(report),
    )
}

/// One line per thing PolyWright needs, each saying what to do when it is
/// missing. Shared with `polywright chat`.
pub fn lines(report: &SetupReport) -> String {
    let git = if report.git_repo {
        "a git repository"
    } else {
        "not a git repository; specialist tasks need one (the window can create it)"
    };
    let state = if report.project_state {
        "kept in .polywright/"
    } else {
        "not kept yet; conversations stay in memory until you agree to .polywright/"
    };
    format!(
        "{key}  Leviath:  {backend}\n  Model:    {model}\n  Git:      {git}\n  State:    {state}\n",
        key = key_line(&report.credentials),
        backend = backend_text(&report.backend),
        model = report.model,
    )
}

/// The API key's line, and its detail on a second line when there is one.
fn key_line(status: &CredentialStatus) -> String {
    let found = match &status.found {
        Some(origin) => format!("found in {}", origin_text(origin)),
        None => format!(
            "missing ({}); store one with `polywright key [--share] < FILE`",
            source_text(status.source)
        ),
    };
    let mut line = format!("  API key:  {found}\n");
    if !status.detail.is_empty() {
        line.push_str(&format!("            {}\n", status.detail));
    }
    line
}

/// Where a key was found, in words.
pub fn origin_text(origin: &KeyOrigin) -> String {
    match origin {
        KeyOrigin::LeviathKeychain => "Leviath's keychain item".to_string(),
        KeyOrigin::PolyWrightKeychain => "PolyWright's keychain item".to_string(),
        KeyOrigin::Environment(name) => format!("the environment variable {name}"),
    }
}

/// Where PolyWright looks for the key, in words.
fn source_text(source: CredentialSource) -> &'static str {
    match source {
        CredentialSource::Leviath => "PolyWright shares Leviath's key",
        CredentialSource::PolyWright => "PolyWright uses its own key",
    }
}

/// Leviath's state, and what to do about it.
fn backend_text(status: &BackendStatus) -> String {
    match status {
        BackendStatus::Unknown => "not checked yet".to_string(),
        BackendStatus::Ready { version } => format!("ready ({version})"),
        BackendStatus::NotInstalled { hint } => format!("not installed; {hint}"),
        BackendStatus::NeedsAttention { problem, remedy } => {
            format!("needs attention: {problem}; {remedy}")
        }
    }
}

#[cfg(test)]
#[path = "setup_tests.rs"]
mod tests;
