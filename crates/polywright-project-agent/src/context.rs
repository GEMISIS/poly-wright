//! What a conversational agent sees on each turn: its instructions, alone;
//! its context, as the named Leviath regions [`crate::context_regions`] lays out,
//! stable ones first so providers can cache the prefix; and the
//! conversation's history, rebuilt verbatim from the transcript with each
//! tool result routed into a region ([`crate::routing`]) left as a pointer,
//! and older tool results trimmed: the conversation is the one part that
//! compacts, in the request only. Pictures and files travel by reference;
//! the reasoner reads their bytes right before it sends.

use std::collections::BTreeSet;
use std::path::Path;

use leviath_core::mime::{BlobRef, Part};
use leviath_core::region::Region;
use leviath_core::region::Volatility::{Rewritten, Stable};
use polywright_backend::tools::{DISPATCH_SPECIALIST, FOLLOW_UP_TASK, PROPOSE_PROJECT};
use polywright_backend::{
    AgentDefinition, CancelToken, ToolSpec, TurnItem, TurnRequest, pinned_region,
};
use polywright_core::conversation::{FileContext, Message, MessageContent, Role};
use polywright_core::kind::KindRef;
use polywright_core::manifest::ProjectManifest;
use polywright_core::panel;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::store::TranscriptRecord;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};
use polywright_core::workspace::WorkspaceManifest;
use serde_json::Value;

use crate::context_regions::{
    self as regions, FILE_REFS, FILES, FILES_TOKENS, KINDS, KINDS_TOKENS, MEDIA_TOKENS, PROJECT,
    PROJECT_TOKENS, RECENT_TASKS,
};
use crate::explore::{PROJECT_MAP, PROJECT_MAP_TOKENS};
use crate::policy;
use crate::routing::{Pointers, Routed};
use crate::selector::Asked;
use crate::service::Service;
use crate::task_tools::ALL_TASKS;
use crate::tools::{self, LIMITS};

/// The cap on each reply's length.
pub(crate) const MAX_OUTPUT_TOKENS: u32 = 8192;
/// The most bytes of a finished task's summary its entry in the `tasks`
/// region carries.
pub(crate) const TASK_SUMMARY_BYTES: usize = 600;
/// The most of the user's messages since the last task was started that a
/// specialist's request carries.
pub(crate) const REQUEST_MESSAGES: usize = 6;
/// The most of the user's messages from before that a request carries, as
/// earlier context.
pub(crate) const EARLIER_MESSAGES: usize = 2;
/// What heads the user's earlier messages in a specialist's request: an
/// earlier task already took them up, so they are context for the request,
/// not what this task is for.
pub(crate) const EARLIER_CONTEXT: &str = "Earlier in the conversation, for context only: an \
     earlier task already took these up, so what they asked for may already be done.";
/// How many of the latest tool rounds a request carries in full.
pub(crate) const FULL_ROUNDS: usize = 6;
/// The most bytes an older tool result keeps in a request.
pub(crate) const OLD_RESULT_BYTES: usize = 4 * 1024;
/// What marks a tool result cut short in a request.
pub(crate) const TRIMMED: &str = "(trimmed)";
/// The most bytes of a panel's node summary the `origin` region carries.
pub(crate) const PANEL_NODES_BYTES: usize = 2 * 1024;
/// The most bytes of a panel's description the `origin` region carries.
pub(crate) const PANEL_DESCRIPTION_BYTES: usize = 400;
/// What marks a panel's data or description cut short in the `origin`
/// region.
pub(crate) const CUT: &str = "...(cut)";

/// The request for one model call of `agent`, over a conversation's records.
pub(crate) fn request(
    service: &Service,
    agent: &AgentDefinition,
    records: &[TranscriptRecord],
    cancel: CancelToken,
) -> TurnRequest {
    let settings = service.user_settings();
    let manifest = service.manifest();
    let preferences = policy::effective_preferences(
        manifest.as_ref().map(|manifest| &manifest.preferences),
        &settings,
    );
    // Its own agents, saved whole or hooked up to an installed blueprint.
    let mine = service.makers();
    let history = history(records);
    let routed = Routed::of(&history);
    // Most stable first, in the order they are sent: the provider caches
    // the prefix that stays the same from one turn to the next.
    let mut context = vec![
        pinned_region(
            PROJECT,
            Stable,
            PROJECT_TOKENS,
            project_block(manifest.as_ref(), &service.project.name),
        ),
        pinned_region(
            KINDS,
            Stable,
            KINDS_TOKENS,
            kinds_block(&service.kinds_text(), &mine),
        ),
    ];
    // A creator sets the project up from its map, when its folder has
    // anything in it.
    if agent.tools.iter().any(|tool| tool.name == PROPOSE_PROJECT) {
        let map = service.project_map();
        context.extend(
            (!map.is_empty())
                .then(|| pinned_region(PROJECT_MAP, Stable, PROJECT_MAP_TOKENS, map.text())),
        );
        // What each part's file can hold, and the spec it is made by.
        context.push(regions::contracts_region());
    }
    // Which model makes and reads each of the kinds' media, and which agent.
    context.extend(
        service
            .media_text()
            .map(|text| pinned_region(crate::media::MEDIA, Stable, MEDIA_TOKENS, text)),
    );
    // Only an agent that dispatches is told whom it can dispatch; those
    // installed in Leviath as last read (the first turn waits briefly for
    // the first read), or that they haven't loaded yet.
    let dispatches = agent.tools.iter().any(|t| t.name == DISPATCH_SPECIALIST);
    let installed = match dispatches {
        true => service.turn_installed(),
        false => crate::leviath_agents::listing::Installed::Listed(Vec::new()),
    };
    if dispatches {
        context.push(regions::specialists_region(
            &service.catalog.specialists,
            &mine,
            &installed,
        ));
    }
    context.push(regions::preferences_region(&preferences));
    // These grow as the conversation goes on, then the ones that are
    // rewritten: the project's state, what the user's latest message is
    // about, and what the agent read for it.
    context.push(regions::decisions_region(&service.ledger()));
    context.extend(regions::attachments_region(records));
    context.extend(regions::file_refs_region(records));
    context.push(pinned_region(
        FILES,
        Rewritten,
        FILES_TOKENS,
        tools::tree(&service.project.root, &LIMITS),
    ));
    // What the project's buttons run, and where they are: asked to build,
    // run or test it, the agent points at the button.
    if dispatches {
        context.extend(service.commands_input().map(|text| {
            pinned_region(regions::COMMANDS, Rewritten, regions::COMMANDS_TOKENS, text)
        }));
    }
    // Its panels, which it reads through its panel tools, never in
    // `.polywright/`.
    if service.store.exists() {
        let workspace = service.store.load_workspace().unwrap_or_default();
        context.push(regions::panels_region(&workspace, |id| {
            service.panel_hash(id)
        }));
    }
    let (tasks, mut pointers) = service.tasks_region(&routed);
    context.push(tasks);
    // How the project's commands last ran, and which wait or run now: it
    // changes at every run's end, so it comes after what changes less.
    if dispatches {
        context.extend(
            service
                .runs_input()
                .map(|text| pinned_region(regions::RUNS, Rewritten, regions::RUNS_TOKENS, text)),
        );
    }
    let mut asked = Asked::latest(records);
    asked.saved = routed.saved.clone();
    let sent: BTreeSet<String> = attached(&history).map(|part| part.sha256.clone()).collect();
    let focus = service.focus(&asked, &sent);
    context.extend(focus.region);
    let (reads, read_pointers) = routed.regions();
    pointers.extend(read_pointers);
    context.extend(reads);
    let origin = service.origin(&asked, latest_file(records), focus.left_out);
    context.extend(regions::origin_region(origin));
    let history = trimmed(routed.pointed(history, &context, &pointers));
    // The chat role's models, the user's pick first ([`Service::chat_models`]).
    let models = service.chat_models(&settings);
    // An installed agent PolyWright can start is one the tools may name.
    let startable = installed
        .listed()
        .iter()
        .filter(|agent| crate::leviath_agents::dispatch::unstartable(&agent.graph).is_none());
    let ids: Vec<String> = mine
        .iter()
        .map(|specialist| specialist.id.clone())
        .chain(startable.map(|agent| agent.name.clone()))
        .collect();
    TurnRequest {
        instructions: agent.instructions.clone(),
        context,
        history,
        tools: dispatchable(&agent.tools, &ids),
        models,
        blobs: service.blob_source(focus.paths),
        effort: Some(settings.effort),
        max_output_tokens: Some(MAX_OUTPUT_TOKENS),
        cancel,
    }
}

impl Service {
    /// The `tasks` region: the latest tasks, or more of them when the agent
    /// asked about every task since the user last wrote, and the report
    /// task_status gave of each task it asked about since then; beside it,
    /// the pointer each of those reports leaves.
    fn tasks_region(&self, routed: &Routed) -> (Region, Pointers) {
        let tasks = self.stored_tasks().unwrap_or_default();
        let recent = match routed.all_tasks {
            true => ALL_TASKS,
            false => RECENT_TASKS,
        };
        regions::tasks_region(&tasks, recent, &routed.tasks)
    }

    /// The `origin` region's entries: the panel the user's latest message
    /// was written from (its title, description, nodes, the project files
    /// it shows, and its version), the file it is about, and what focus
    /// left out.
    fn origin(
        &self,
        asked: &Asked,
        file: Option<FileContext>,
        left_out: Option<String>,
    ) -> Vec<String> {
        let mut entries = Vec::new();
        if let Some(panel) = &asked.panel {
            let workspace = self.store.load_workspace().unwrap_or_default();
            let mut text = panel_block(panel, &workspace);
            text.push_str(&version_line(self.panel_hash(panel)));
            entries.push(text);
        }
        entries.extend(file.map(|file| self.file_line(&file)));
        entries.extend(left_out);
        entries
    }
}

/// What the `origin` region's line for a message asked from the editor
/// about `file` starts with: where the file's reference is.
pub(crate) fn asked_line(file: &FileContext) -> String {
    let key = regions::file_ref_key(file);
    format!(
        "The user is asking from the editor, about `{}`: it is in [{FILE_REFS}] → ### [{key}].",
        file.path
    )
}

/// The `origin` region's line for a message asked from the editor about
/// `file`, when it is text, which the agent that makes its part, if it is
/// one, changes ([`Service::file_line`] says what of a picture, sound or
/// video).
pub(crate) fn file_line(file: &FileContext) -> String {
    let line = asked_line(file);
    match &file.part {
        Some(part) => format!(
            "{line} It is the `{}` part of `{}`: what they ask of it is that part's agent's \
             work.",
            part.slot, part.item
        ),
        None => line,
    }
}

/// The references of everything attached to the user's messages in
/// `history`.
fn attached(history: &[TurnItem]) -> impl Iterator<Item = &BlobRef> {
    history
        .iter()
        .flat_map(|item| match item {
            TurnItem::User { parts, .. } => parts.as_slice(),
            _ => &[],
        })
        .filter_map(Part::blob)
}

/// The `kinds` region: the project's kinds (`kinds`, from
/// [`Service::kinds_text`]), then the project's agents that take in or
/// make items, with the kinds they consume and produce.
pub(crate) fn kinds_block(kinds: &str, agents: &[ProjectSpecialist]) -> String {
    let lines: Vec<String> = agents
        .iter()
        .filter(|agent| !agent.consumes.is_empty() || !agent.produces.is_empty())
        .map(|agent| {
            let list = |kinds: &[KindRef]| match kinds.is_empty() {
                true => "nothing".to_string(),
                false => kinds
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            };
            format!(
                "- {} ({}): consumes {}; produces {}",
                agent.id,
                agent.name,
                list(&agent.consumes),
                list(&agent.produces)
            )
        })
        .collect();
    match lines.is_empty() {
        true => kinds.to_string(),
        false => format!(
            "{kinds}\n\nThe project's agents that work on items:\n{}",
            lines.join("\n")
        ),
    }
}

/// The agent's `tools`, with `ids` (the project's own specialists) added to
/// what dispatch_specialist and follow_up_task may name.
pub(crate) fn dispatchable(tools: &[ToolSpec], ids: &[String]) -> Vec<ToolSpec> {
    let mut tools = tools.to_vec();
    let names = tools
        .iter_mut()
        .filter(|tool| [DISPATCH_SPECIALIST, FOLLOW_UP_TASK].contains(&tool.name.as_str()))
        .filter_map(|tool| {
            tool.parameters
                .pointer_mut("/properties/specialist/enum")
                .and_then(serde_json::Value::as_array_mut)
        });
    for names in names {
        names.extend(ids.iter().map(|id| serde_json::Value::String(id.clone())));
    }
    // run names the project's own agents alone, and is left out while
    // there are none.
    let run = polywright_backend::tools::RUN;
    tools.retain(|tool| tool.name != run || !ids.is_empty());
    for tool in tools.iter_mut().filter(|tool| tool.name == run) {
        let named = serde_json::json!(ids);
        let properties = &mut tool.parameters["properties"];
        properties["agent"]["enum"] = named.clone();
        properties["then"]["items"]["properties"]["agent"]["enum"] = named;
    }
    tools
}

/// The `project` block: the manifest as TOML, or the folder's name.
pub(crate) fn project_block(manifest: Option<&ProjectManifest>, folder: &str) -> String {
    match manifest {
        Some(manifest) => toml::to_string(manifest).expect("a manifest always serializes to TOML"),
        None => format!("{folder} (no manifest yet)"),
    }
}

/// `tasks` in a line each, oldest first: the latest `recent` of them, and
/// every one still going however old. A finished task's line ends with its
/// result, in the specialist's words.
pub(crate) fn tasks_list(tasks: &[TaskRecord], recent: usize) -> String {
    if tasks.is_empty() {
        return "No tasks yet.".to_string();
    }
    let skip = tasks.len().saturating_sub(recent);
    let lines: Vec<String> = tasks
        .iter()
        .enumerate()
        .filter(|(index, task)| *index >= skip || !task.status.is_terminal())
        .map(|(_, task)| task_line(task))
        .collect();
    lines.join("\n")
}

/// One task: its title and id, specialist, status (with its stage), what
/// became of its changes, the files it changed, and then its result.
pub(crate) fn task_line(task: &TaskRecord) -> String {
    let line = changes_line(task);
    let summary = task
        .result
        .as_ref()
        .map(|result| {
            result
                .summary
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|summary| !summary.is_empty());
    match summary {
        Some(summary) => format!(
            "{line}\n  Result: {}",
            clipped(&summary, TASK_SUMMARY_BYTES)
        ),
        None => line,
    }
}

fn changes_line(task: &TaskRecord) -> String {
    let changed: Vec<String> = task
        .result
        .iter()
        .flat_map(|result| &result.changed_files)
        .map(|file| file.path.clone())
        .collect();
    let files = if changed.is_empty() {
        "no files changed".to_string()
    } else {
        format!("changed {}", crate::task_report::capped(changed).join(", "))
    };
    format!(
        "- {} [{}] ({}, {}; changes {}): {files}",
        task.title,
        task.id.0,
        task.specialist,
        status_label(&task.status),
        disposition_label(task.disposition)
    )
}

/// A task status in a few words.
pub(crate) fn status_label(status: &TaskStatus) -> String {
    match status {
        TaskStatus::Queued => "queued".to_string(),
        TaskStatus::Starting => "starting".to_string(),
        TaskStatus::Running { stage: Some(stage) } => format!("running: {stage}"),
        TaskStatus::Running { stage: None } => "running".to_string(),
        TaskStatus::NeedsAttention { reason } => format!("needs attention: {reason}"),
        TaskStatus::Succeeded => "succeeded".to_string(),
        TaskStatus::Failed { message } => format!("failed: {message}"),
        TaskStatus::Cancelled => "cancelled".to_string(),
    }
}

fn disposition_label(disposition: TaskDisposition) -> &'static str {
    match disposition {
        TaskDisposition::Pending => "not landed",
        TaskDisposition::Applied => "applied",
        TaskDisposition::Discarded => "discarded",
        TaskDisposition::Landed => "landed",
        TaskDisposition::Resolving => "resolving conflicts",
        TaskDisposition::NeedsYou => "a file waits for the user",
        TaskDisposition::Undone => "undone",
    }
}

/// The panel the user's latest message was written from, if it was written
/// from one. Answers to questions are not messages the user wrote from a panel,
/// so they are passed over.
pub(crate) fn asked_from(records: &[TranscriptRecord]) -> Option<String> {
    latest_asked(records).and_then(|message| message.panel)
}

/// The part of a file the user's latest message is about, if it was asked
/// from the editor.
pub(crate) fn latest_file(records: &[TranscriptRecord]) -> Option<FileContext> {
    latest_asked(records).and_then(|message| message.file.map(|file| *file))
}

/// The latest message the user wrote, passing over answers to questions.
fn latest_asked(records: &[TranscriptRecord]) -> Option<Message> {
    messages(records).into_iter().rev().find(|message| {
        message.role == Role::User && matches!(message.content, MessageContent::Text { .. })
    })
}

/// `text` as the model sees it: marked `[from panel <id>]` when the user
/// wrote it from the panel `panel`, so every message in the history keeps
/// where it was asked from. A panel's id names its file, so it is clear on
/// its own.
pub(crate) fn from_panel(panel: Option<&str>, text: String) -> String {
    match panel {
        Some(panel) => format!("{PANEL_MARKER}{panel}] {text}"),
        None => text,
    }
}

/// The panel `text` says it was written from, by [`from_panel`]'s marker.
pub(crate) fn panel_marker(text: &str) -> Option<&str> {
    let rest = text.strip_prefix(PANEL_MARKER)?;
    rest.split_once(']').map(|(panel, _)| panel)
}

/// What [`from_panel`]'s marker starts with.
const PANEL_MARKER: &str = "[from panel ";

/// The `origin` region's panel entry: which panel the user is asking from, with its title,
/// description and the nodes of its pipeline, each cut to a small size. A
/// panel that is no longer in the workspace is named by its id alone.
pub(crate) fn panel_block(id: &str, workspace: &WorkspaceManifest) -> String {
    let Some(view) = workspace.views.iter().find(|view| view.id == id) else {
        return format!(
            "The user is asking from the panel \"{id}\", which is not in the workspace \
             (it may have been removed)."
        );
    };
    if let Some(error) = &view.error {
        let file = panel::panel_path(Path::new(""), view.storage, id);
        return format!(
            "The user is asking from the panel \"{id}\", whose file, {}, has an error: \
             {error}\nTo fix it, call set_panel with `panel` \"{id}\" and a `request` saying what it \
             should show: the panel builder arranges it anew.",
            file.display()
        );
    }
    let description = clipped(&view.description, PANEL_DESCRIPTION_BYTES);
    format!(
        "The user is asking from the panel \"{id}\".\nTitle: {}\nDescription: {description}\n\
         Nodes: {}",
        view.title,
        clipped(&nodes(&view.doc), PANEL_NODES_BYTES)
    )
}

/// What a panel document's pipeline is made of, such as `sources: history
/// (state); commands: jest`: each kind of node, with each node's id and its
/// own kind where it has one, or `none`.
pub(crate) fn nodes(document: &Value) -> String {
    let groups: Vec<String> = ["sources", "transforms", "commands", "sinks"]
        .into_iter()
        .filter_map(|group| {
            let nodes = document.get(group)?.as_object().filter(|n| !n.is_empty())?;
            let named: Vec<String> = nodes
                .iter()
                .map(
                    |(id, node)| match node.get("kind").and_then(Value::as_str) {
                        Some(kind) => format!("{id} ({kind})"),
                        None => id.clone(),
                    },
                )
                .collect();
            Some(format!("{group}: {}", named.join(", ")))
        })
        .collect();
    match groups.is_empty() {
        true => "none".to_string(),
        false => groups.join("; "),
    }
}

/// The line the `origin` region's panel entry ends with when the panel is at `version`.
pub(crate) fn version_line(version: Option<String>) -> String {
    version.map_or(String::new(), |version| {
        format!("\nVersion: {version} (read_panel shows it whole; base a change on it)")
    })
}

/// `text` cut to at most `limit` bytes at a character boundary, marked
/// [`CUT`] when anything was left out.
pub(crate) fn clipped(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_string();
    }
    let end = text.floor_char_boundary(limit);
    format!("{}{CUT}", text.get(..end).unwrap_or_default())
}

/// The model history: every item of every `ModelItems` record, in order.
/// An item that no longer parses is left out rather than sent malformed.
pub(crate) fn history(records: &[TranscriptRecord]) -> Vec<TurnItem> {
    records
        .iter()
        .flat_map(|record| match record {
            TranscriptRecord::ModelItems { items } => items.as_slice(),
            TranscriptRecord::Message { .. } | TranscriptRecord::Opened { .. } => &[],
        })
        .filter_map(|item| serde_json::from_value(item.clone()).ok())
        .collect()
}

/// `history` for a request: each tool result older than the last
/// [`FULL_ROUNDS`] rounds is cut to [`OLD_RESULT_BYTES`], so long sessions of
/// file reads keep fitting the model's window. The transcript itself keeps
/// every result verbatim. A round is a run of consecutive tool results.
pub(crate) fn trimmed(mut history: Vec<TurnItem>) -> Vec<TurnItem> {
    let mut rounds = 0;
    let mut in_round = false;
    for item in history.iter_mut().rev() {
        let TurnItem::ToolResult { output, .. } = item else {
            in_round = false;
            continue;
        };
        if !in_round {
            rounds += 1;
            in_round = true;
        }
        if rounds > FULL_ROUNDS && output.len() > OLD_RESULT_BYTES {
            *output = trim(output);
        }
    }
    history
}

/// `output` cut to at most [`OLD_RESULT_BYTES`] at a character boundary,
/// marked [`TRIMMED`].
fn trim(output: &str) -> String {
    let end = output
        .char_indices()
        .map(|(index, _)| index)
        .take_while(|index| *index <= OLD_RESULT_BYTES)
        .last()
        .unwrap_or_default();
    let kept = output.get(..end).unwrap_or_default();
    format!("{kept}\n{TRIMMED}")
}

/// The ids of tool calls in `history` that have no result yet, in order.
pub(crate) fn dangling_calls(history: &[TurnItem]) -> Vec<String> {
    let mut open: Vec<String> = Vec::new();
    for item in history {
        match item {
            TurnItem::ToolCall { id, .. } => open.push(id.clone()),
            TurnItem::ToolResult { id, .. } => open.retain(|call| call != id),
            _ => {}
        }
    }
    open
}

/// The messages among `records`, in order.
pub(crate) fn messages(records: &[TranscriptRecord]) -> Vec<Message> {
    records
        .iter()
        .filter_map(|record| match record {
            TranscriptRecord::Message { message } => Some(message.clone()),
            TranscriptRecord::ModelItems { .. } | TranscriptRecord::Opened { .. } => None,
        })
        .collect()
}

/// What the user asked a task for, in their words: the request, and what
/// they said before it that an earlier task already took up.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Requests {
    /// The user's messages since the last task was started, as peers: what
    /// this task is for.
    pub(crate) latest: String,
    /// The few before them, which an earlier task took up: context only.
    pub(crate) earlier: String,
}

impl Requests {
    /// `request` (the latest words, or what is made of them), then the
    /// earlier ones under [`EARLIER_CONTEXT`] when there are any.
    pub(crate) fn around(&self, request: &str) -> String {
        match self.earlier.is_empty() {
            true => request.to_owned(),
            false => format!("{request}\n\n{EARLIER_CONTEXT}\n\n{}", self.earlier),
        }
    }

    /// The request, then the earlier context.
    pub(crate) fn text(&self) -> String {
        self.around(&self.latest)
    }
}

/// What the user asked for, split at the last task started before their
/// latest message: every message of theirs after it is the request, as
/// peers (an answer to a question with what it answers), and the few before
/// it are earlier context, which that task took up. With no task started
/// before, all of them are the request.
pub(crate) fn requests(records: &[TranscriptRecord]) -> Requests {
    let mut said: Vec<(String, usize)> = Vec::new();
    let mut started: Vec<usize> = Vec::new();
    for (at, message) in messages(records).into_iter().enumerate() {
        match (message.role, message.content) {
            (Role::User, MessageContent::Text { text }) => said.push((text, at)),
            (_, MessageContent::TaskStarted { .. }) => started.push(at),
            _ => {}
        }
    }
    let last = said.last().map_or(0, |(_, at)| *at);
    let cut = started.into_iter().rfind(|at| *at < last);
    let (before, after): (Vec<_>, Vec<_>) = said
        .into_iter()
        .partition(|(_, at)| cut.is_some_and(|cut| *at < cut));
    let join = |texts: Vec<(String, usize)>, most: usize| {
        let skip = texts.len().saturating_sub(most);
        let kept: Vec<String> = texts.into_iter().skip(skip).map(|(text, _)| text).collect();
        kept.join("\n\n")
    };
    Requests {
        latest: join(after, REQUEST_MESSAGES),
        earlier: join(before, EARLIER_MESSAGES),
    }
}

#[cfg(test)]
mod tests;
