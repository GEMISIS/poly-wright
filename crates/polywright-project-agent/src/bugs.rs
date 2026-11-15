//! Bug reports about PolyWright itself: the Project Agent drafts one with
//! `report_bug`, and `Command::FileBugReport` files one the user confirmed
//! on GitHub, through the bug filer and a GitHub MCP server the user set
//! up in the task runner.
//!
//! Filing is a one-way door the user walked through in the Report dialog,
//! which showed them the exact title and body: the issue is built here from
//! the command alone ([`issue_body`]), so what is filed is what they saw.
//!
//! A conversation never reaches the bug filer unless the draft includes it.
//! Its run gets the title, the body and the report's text files, and no
//! context block about the conversation; and a report whose zip holds a
//! conversation ([`is_conversation_file`]) is refused outright when the
//! draft leaves conversations out, so nothing of one is sent anywhere.
//!
//! Without a GitHub server, or when anything else stops it, filing is
//! refused about [`Subject::BugReport`], and the Report dialog falls back
//! to opening the issue in the browser.

use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use polywright_backend::tools::{BUG_FILER_STAGE, BugFiled, DispatchArgs, ReportBugArgs};
use polywright_backend::{BackendError, McpServer, github_server};
use polywright_core::TaskId;
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::diagnostics::{
    BugDraft, BundleFile, BundleResult, GIST_LINE, LOCAL_LINE, REPO_NAME, REPO_OWNER, Redactor,
    gist_files, is_conversation_file, is_issue_url, issue_body,
};
use polywright_core::setup::BackendStatus;
use polywright_core::task::{TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::{Event, Subject};
use serde_json::Value;

use crate::service::Service;
use crate::specialists::user_decision;
use crate::tasks::Launch;

/// The tools of a GitHub MCP server the bug filer may call, without
/// asking: creating an issue (`issue_write` on newer servers) and a gist.
pub(crate) const FILER_TOOLS: [&str; 3] = ["create_issue", "issue_write", "create_gist"];

/// The largest file of a report's zip that is read.
pub const MAX_ENTRY: u64 = 4 * 1024 * 1024;

/// Why filing is refused without a GitHub server.
pub(crate) const NO_GITHUB: &str = "The task runner has no GitHub server set up, so \
    PolyWright can't file this itself. Open the issue in your browser instead.";

/// Why filing is refused for a report that holds a conversation the draft
/// leaves out.
pub(crate) const CONVERSATION_LEFT_OUT: &str = "This report holds a conversation, but you chose \
    to leave conversations out, so nothing was sent. Create the report again without it.";

/// Why filing is refused when the bug filer did not come back with an
/// issue.
pub(crate) const NOT_FILED: &str = "The bug report couldn't be filed on GitHub. Open the issue \
    in your browser instead.";

/// What `report_bug` is told when the draft is open in the Report dialog.
pub(crate) const DRAFTED: &str = "The Report dialog is open with your draft. The user checks \
    it and chooses what the report includes; nothing is sent until they confirm it there.";

/// What `report_bug` adds when the draft proposes including the
/// conversation.
pub(crate) const WITH_CONVERSATION: &str = " The draft proposes including this conversation: \
    tell the user it would be included, and that they can exclude it in the dialog.";

impl Service {
    /// report_bug: draft a bug report about PolyWright and open the Report
    /// dialog with it. Nothing is filed.
    pub(crate) fn report_bug(&self, args: ReportBugArgs) -> Result<String, String> {
        if args.title.trim().is_empty() || args.description.trim().is_empty() {
            return Err(
                "report_bug needs a title and a description; call it again with both.".to_string(),
            );
        }
        let known: Vec<TaskId> = self
            .store
            .load_tasks()
            .unwrap_or_default()
            .into_iter()
            .map(|record| record.id)
            .collect();
        let runs: Vec<TaskId> = args
            .runs
            .iter()
            .map(|id| TaskId(id.trim().to_string()))
            .collect();
        if let Some(unknown) = runs.iter().find(|id| !known.contains(id)) {
            return Err(format!(
                "There is no task with the id \"{}\". Use the ids in brackets in the tasks \
                 context, or leave runs out.",
                unknown.0
            ));
        }
        let draft = BugDraft {
            title: args.title.trim().to_string(),
            description: bug_description(&args),
            include_conversation: args.include_conversation,
            runs,
        };
        self.emit(Event::BugReportDraft(draft));
        let mut result = DRAFTED.to_string();
        if args.include_conversation {
            result.push_str(WITH_CONVERSATION);
        }
        Ok(result)
    }

    /// Tell the UI whether the task runner has a GitHub MCP server, once
    /// `backend` is ready; `false` until it is, or when its servers cannot
    /// be read. Returns the server.
    pub(crate) fn report_integrations(&self, backend: &BackendStatus) -> Option<McpServer> {
        let github = match backend {
            BackendStatus::Ready { .. } => {
                match self.runtime.block_on(self.backend.mcp_servers()) {
                    Ok(servers) => github_server(&servers).cloned(),
                    // Right after a key is stored, Leviath reads ready
                    // before its server answers (`polywright setup` saw
                    // /graphql refuse): a server not serving yet is no
                    // fault, and the next check reads it again.
                    Err(error @ (BackendError::Unavailable(_) | BackendError::Transport(_))) => {
                        tracing::debug!(%error, "the task runner's server is not serving yet");
                        None
                    }
                    Err(error) => {
                        tracing::warn!(%error, "the task runner's MCP servers could not be read");
                        None
                    }
                }
            }
            _ => None,
        };
        self.emit(Event::Integrations {
            github_mcp: github.is_some(),
        });
        github
    }

    /// FileBugReport: file the report the user confirmed, on its own task.
    pub(crate) fn file_bug_report(self: &Arc<Self>, draft: BugDraft, bundle: BundleResult) {
        self.spawn(Box::new(move |service| {
            if let Err(message) = service.file(&draft, &bundle) {
                service.refuse(Subject::BugReport, message);
            }
        }));
    }

    /// Check that the report can be filed, then start the bug filer with
    /// exactly what the user confirmed.
    fn file(self: &Arc<Self>, draft: &BugDraft, bundle: &BundleResult) -> Result<(), String> {
        let backend = self.probe_backend();
        let github = self
            .report_integrations(&backend)
            .ok_or(NO_GITHUB.to_string())?;
        if let Some(problem) = self.run_problem() {
            return Err(problem);
        }
        let files = read_bundle(&bundle.path)
            .map_err(|error| format!("Couldn't read the report's zip: {error}"))?;
        if !draft.include_conversation && files.iter().any(|file| is_conversation_file(&file.name))
        {
            return Err(CONVERSATION_LEFT_OUT.to_string());
        }
        let body = issue_body(draft, bundle, &files);
        let current = self.state().current.clone();
        let owner = match current {
            Some(id) => id,
            None => self.open_conversation(),
        };
        let record = user_decision(
            Some(&owner),
            format!("File the bug report \"{}\" on GitHub", draft.title),
            format!("File it on {REPO_OWNER}/{REPO_NAME}"),
            (Door::OneWay, DecisionCategory::External, Impact::High),
            DecisionStatus::Accepted,
            None,
        );
        self.record_decision(&mut self.state(), record);
        let mut definition = self.catalog.bug_filer.clone();
        definition.graph = filer_graph(&definition.graph, &github);
        self.launch(Launch {
            args: DispatchArgs {
                copy: Vec::new(),
                repairing: None,
                specialist: definition.id.clone(),
                title: "File the bug report on GitHub".to_string(),
                task: filer_task(),
                constraints: Vec::new(),
                acceptance: Vec::new(),
                live_view: false,
                items: Vec::new(),
                target: None,
                new_panels: Vec::new(),
                focus: None,
                ambiguous: false,
                animation: None,
                slot: None,
                count: None,
                missing: false,
                file: None,
                inputs: Default::default(),
            },
            definition,
            conversation: owner,
            caller: None,
            scout: None,
            context: vec![
                ("issue_title".to_string(), draft.title.clone()),
                ("issue_body".to_string(), body),
                ("gist_files".to_string(), gist_text(&gist_files(&files))),
            ],
            allow: filer_tools(&github),
            filing: true,
            resolving: None,
        })
    }

    /// The bug filer finished: show the issue it filed, or refuse.
    pub(crate) fn filed(&self, record: &TaskRecord, result: &TaskResult) {
        let filed = (record.status == TaskStatus::Succeeded)
            .then(|| serde_json::from_str::<BugFiled>(result.summary.trim()).ok())
            .flatten()
            .filter(|filed| is_issue_url(&filed.issue_url));
        match filed {
            Some(filed) => self.emit(Event::BugReportFiled {
                url: filed.issue_url,
            }),
            None => self.refuse(Subject::BugReport, NOT_FILED.to_string()),
        }
    }
}

/// A draft's description: what went wrong, then the steps, what was
/// expected and what happened instead, each under its own heading when
/// the agent knows it.
pub(crate) fn bug_description(args: &ReportBugArgs) -> String {
    let mut parts = vec![args.description.trim().to_string()];
    let steps: Vec<String> = args
        .steps
        .iter()
        .map(|step| step.trim())
        .filter(|step| !step.is_empty())
        .enumerate()
        .map(|(index, step)| format!("{}. {step}", index + 1))
        .collect();
    if !steps.is_empty() {
        parts.push(format!("### Steps to reproduce\n{}", steps.join("\n")));
    }
    let sections = [
        ("Expected", &args.expected),
        ("What happened", &args.actual),
    ];
    for (heading, text) in sections {
        let text = text.as_deref().map(str::trim).unwrap_or_default();
        if !text.is_empty() {
            parts.push(format!("### {heading}\n{text}"));
        }
    }
    parts.join("\n\n")
}

/// The text files of the report's zip at `path`, in the zip's order, each
/// redacted again: the launcher redacted them already, and redacting is
/// cheap. Anything that is not UTF-8 text, or larger than [`MAX_ENTRY`],
/// is left out.
pub fn read_bundle(path: &Path) -> Result<Vec<BundleFile>, zip::result::ZipError> {
    let redactor =
        std::env::home_dir().map_or_else(Redactor::default, |home| Redactor::with_home(&home));
    let mut archive = zip::ZipArchive::new(std::fs::File::open(path)?)?;
    let mut files = Vec::new();
    for index in 0..archive.len() {
        let read = archive
            .by_index(index)
            .and_then(|entry| text_file(entry, &redactor));
        files.extend(read?);
    }
    Ok(files)
}

/// `entry` as a text file, redacted; `None` for a folder, a file larger
/// than [`MAX_ENTRY`], or one that is not UTF-8 text.
fn text_file(
    entry: zip::read::ZipFile<'_, std::fs::File>,
    redactor: &Redactor,
) -> Result<Option<BundleFile>, zip::result::ZipError> {
    if !entry.is_file() || entry.size() > MAX_ENTRY {
        return Ok(None);
    }
    let name = entry.name().map(std::borrow::Cow::into_owned);
    name.and_then(|name| {
        let mut bytes = Vec::new();
        let read = entry.take(MAX_ENTRY).read_to_end(&mut bytes);
        read.map_err(zip::result::ZipError::from).map(|_| {
            String::from_utf8(bytes)
                .ok()
                .filter(|text| !text.contains('\0'))
                .map(|text| BundleFile {
                    name,
                    text: redactor.redact(&text),
                })
        })
    })
}

/// The tools of `server` the bug filer is given, and may call without
/// asking ([`FILER_TOOLS`]).
pub(crate) fn filer_tools(server: &McpServer) -> Vec<String> {
    FILER_TOOLS.iter().map(|tool| server.tool(tool)).collect()
}

/// The bug filer's `graph` with `server`'s tools added to its
/// [`BUG_FILER_STAGE`] stage, by name: a name the server does not offer
/// grants nothing, and no other tool of the server is reachable.
pub(crate) fn filer_graph(graph: &Value, server: &McpServer) -> Value {
    let mut graph = graph.clone();
    let stages = graph.get_mut("stages").and_then(Value::as_array_mut);
    let stages = stages.into_iter().flatten();
    for stage in stages.filter(|stage| stage["name"] == BUG_FILER_STAGE) {
        let mut tools = stage["tools"].as_array().cloned().unwrap_or_default();
        tools.extend(filer_tools(server).into_iter().map(Value::String));
        stage["tools"] = Value::Array(tools);
    }
    graph
}

/// The bug filer's task: where to file, and the two ways the body ends.
pub(crate) fn filer_task() -> String {
    format!(
        "File the bug report the user confirmed on GitHub, in {REPO_OWNER}/{REPO_NAME}: the \
         title in `issue_title` and the body in `issue_body`, word for word.\n\n\
         If you made a gist, end the body with this line, the gist's address in place of \
         {{gist_url}}:\n{GIST_LINE}\n\nOtherwise end it with this line:\n{LOCAL_LINE}"
    )
}

/// The report's files as the bug filer's `gist_files` input: each after a
/// `--- file: <name> ---` line.
pub(crate) fn gist_text(files: &[BundleFile]) -> String {
    files
        .iter()
        .map(|file| format!("--- file: {} ---\n{}", file.name, file.text.trim_end()))
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
#[path = "bugs/tests.rs"]
pub(crate) mod tests;
