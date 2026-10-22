//! What the Project Agent sees on each turn: its instructions, its context
//! as Leviath regions (`project`, `kinds`, `files`, `decisions`, `tasks`,
//! `panels`, then the ones that follow the user's latest message: `panel`,
//! `attachments` and `focus`, from [`crate::selector`]), stable ones first so
//! providers can cache the prefix, and the conversation's history, rebuilt
//! verbatim from the transcript, with older tool results trimmed in the
//! request only. Pictures and files travel by reference; the reasoner reads
//! their bytes right before it sends.

use std::collections::BTreeSet;
use std::path::Path;

use leviath_core::mime::{BlobRef, Part};
use leviath_core::region::Volatility::{Rewritten, Stable};
use polywright_backend::tools::{DISPATCH_SPECIALIST, FOLLOW_UP_TASK};
use polywright_backend::{
    AgentDefinition, CancelToken, SpecialistDefinition, ToolSpec, TurnItem, TurnRequest,
    text_region,
};
use polywright_core::conversation::{Message, MessageContent, Role};
use polywright_core::decision::{DecisionRecord, DecisionStatus};
use polywright_core::kind::{self, KindRef};
use polywright_core::manifest::ProjectManifest;
use polywright_core::panel;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::store::TranscriptRecord;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};
use polywright_core::workspace::WorkspaceManifest;
use serde_json::Value;

use crate::policy::{self, EffectivePreferences};
use crate::selector::Asked;
use crate::service::Service;
use crate::specialists::describe_needs;
use crate::tools::{self, LIMITS};

/// The cap on each reply's length.
pub(crate) const MAX_OUTPUT_TOKENS: u32 = 8192;
/// How many recent tasks the `tasks` block lists, besides any still going.
pub(crate) const RECENT_TASKS: usize = 10;
/// The most bytes of a finished task's summary its line in the `tasks`
/// block carries.
pub(crate) const TASK_SUMMARY_BYTES: usize = 600;
/// How many accepted decisions the `decisions` block lists.
pub(crate) const RECENT_DECISIONS: usize = 30;
/// How many of the user's latest messages a specialist is given.
pub(crate) const REQUEST_MESSAGES: usize = 3;
/// How many of the latest tool rounds a request carries in full.
pub(crate) const FULL_ROUNDS: usize = 6;
/// The most bytes an older tool result keeps in a request.
pub(crate) const OLD_RESULT_BYTES: usize = 4 * 1024;
/// What marks a tool result cut short in a request.
pub(crate) const TRIMMED: &str = "(trimmed)";
/// The most bytes of a panel's node summary the `panel` block carries.
pub(crate) const PANEL_NODES_BYTES: usize = 2 * 1024;
/// The most bytes of a panel's description the `panel` block carries.
pub(crate) const PANEL_DESCRIPTION_BYTES: usize = 400;
/// What marks a panel's data or description cut short in the `panel` block.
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
    let ledger = service.ledger();
    let mine = service.project_specialists();
    // Most stable first, in the order they are sent: the provider caches
    // the prefix that stays the same from one turn to the next.
    let mut context = vec![
        text_region(
            "project",
            Stable,
            project_block(manifest.as_ref(), &service.project.name),
        ),
        text_region("kinds", Stable, kinds_block(&service.kinds_text(), &mine)),
    ];
    // Which model makes and reads each of the kinds' media, and which agent.
    context.extend(
        service
            .media_text()
            .map(|text| text_region(crate::media::MEDIA, Stable, text)),
    );
    context.extend([
        text_region("files", Stable, tools::tree(&service.project.root, &LIMITS)),
        text_region("decisions", Stable, decisions_block(&ledger)),
        text_region(
            "tasks",
            Rewritten,
            tasks_block(&service.store.load_tasks().unwrap_or_default()),
        ),
    ]);
    // Its panels, which it reads through its panel tools, never in
    // `.polywright/`.
    if service.store.exists() {
        let workspace = service.store.load_workspace().unwrap_or_default();
        let text = panels_block(&workspace, |id| service.panel_hash(id));
        context.push(text_region("panels", Rewritten, text));
    }
    // Last, because these change with the user's latest message and the
    // regions before them stay the same for the provider's cache.
    let asked = Asked::latest(records);
    if let Some(panel) = &asked.panel {
        let workspace = service.store.load_workspace().unwrap_or_default();
        let mut text = panel_block(panel, &workspace);
        text.push_str(&shown_files(panel, &workspace));
        text.push_str(&version_line(service.panel_hash(panel)));
        context.push(text_region("panel", Rewritten, text));
    }
    if let Some(text) = attachments_block(records) {
        context.push(text_region(ATTACHMENTS, Rewritten, text));
    }
    let history = trimmed(history(records));
    let sent: BTreeSet<String> = attached(&history).map(|part| part.sha256.clone()).collect();
    let focus = service.focus(&asked, &sent);
    let media = !focus.paths.is_empty() || !sent.is_empty();
    context.extend(focus.region);
    // Asked only when there is something besides text to send.
    let input_types = match media {
        true => service.model_inputs(&settings.model),
        false => Vec::new(),
    };
    let ids: Vec<String> = mine
        .iter()
        .map(|specialist| specialist.id.clone())
        .collect();
    TurnRequest {
        instructions: instructions(agent, &service.catalog.specialists, &mine, &preferences),
        context,
        history,
        tools: dispatchable(&agent.tools, &ids),
        model: settings.model,
        input_types,
        blobs: service.blob_source(focus.paths),
        effort: Some(settings.effort),
        max_output_tokens: Some(MAX_OUTPUT_TOKENS),
        cancel,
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

/// The region that lists what the user attached in this conversation.
pub(crate) const ATTACHMENTS: &str = "attachments";

/// How many of the latest attachments the `attachments` region lists.
pub(crate) const RECENT_ATTACHMENTS: usize = 20;

/// The `attachments` region: what the user attached in this conversation,
/// the latest [`RECENT_ATTACHMENTS`] of it, oldest first, each as its item
/// and its stand-in; `None` when nothing was.
pub(crate) fn attachments_block(records: &[TranscriptRecord]) -> Option<String> {
    let all: Vec<String> = messages(records)
        .iter()
        .flat_map(|message| &message.attachments)
        .map(|attachment| {
            format!(
                "- {}/{}: {}",
                kind::ATTACHMENT,
                attachment.item.0,
                attachment.blob.stand_in
            )
        })
        .collect();
    if all.is_empty() {
        return None;
    }
    let skip = all.len().saturating_sub(RECENT_ATTACHMENTS);
    Some(format!(
        "What the user attached in this conversation, by item, oldest first; a picture \
         or clip is sent with the message it came with.\n{}",
        all[skip..].join("\n")
    ))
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

/// The agent's instructions, then the specialists it can dispatch (the
/// built-in ones, then the project's own with their content needs), then the
/// user's preferences in words.
pub(crate) fn instructions(
    agent: &AgentDefinition,
    specialists: &[SpecialistDefinition],
    mine: &[ProjectSpecialist],
    preferences: &EffectivePreferences,
) -> String {
    let mut text = agent.instructions.clone();
    text.push_str("\n\n# Specialists you can dispatch\n");
    for specialist in specialists {
        let line = specialist_line(
            &specialist.id,
            &specialist.description,
            specialist.read_only,
        );
        text.push_str(&format!("{line}\n"));
    }
    for specialist in mine {
        let line = specialist_line(
            &specialist.id,
            &specialist.description,
            specialist.read_only,
        );
        let needs = if specialist.needs.is_empty() {
            String::new()
        } else {
            format!("; its model must {}", describe_needs(&specialist.needs))
        };
        text.push_str(&format!("{line} (designed for this project{needs})\n"));
    }
    text.push_str("\n# The user's decision preferences\n");
    text.push_str(&policy::describe(preferences));
    text
}

/// One specialist in the list, such as "- investigator: ... (read-only)".
fn specialist_line(id: &str, description: &str, read_only: bool) -> String {
    let read_only = if read_only { " (read-only)" } else { "" };
    format!("- {id}: {description}{read_only}")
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
    tools
}

/// The `project` block: the manifest as TOML, or the folder's name.
pub(crate) fn project_block(manifest: Option<&ProjectManifest>, folder: &str) -> String {
    match manifest {
        Some(manifest) => toml::to_string(manifest).expect("a manifest always serializes to TOML"),
        None => format!("{folder} (no manifest yet)"),
    }
}

/// The `tasks` block: the latest tasks and every one still going, oldest
/// first.
pub(crate) fn tasks_block(tasks: &[TaskRecord]) -> String {
    tasks_list(tasks, RECENT_TASKS)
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
fn task_line(task: &TaskRecord) -> String {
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
    let changed: Vec<&str> = task
        .result
        .iter()
        .flat_map(|result| &result.changed_files)
        .map(|file| file.path.as_str())
        .collect();
    let files = if changed.is_empty() {
        "no files changed".to_string()
    } else {
        format!("changed {}", changed.join(", "))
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

/// The `decisions` block: the latest accepted decisions, oldest first.
pub(crate) fn decisions_block(ledger: &[DecisionRecord]) -> String {
    let accepted: Vec<&DecisionRecord> = ledger
        .iter()
        .filter(|record| record.status == DecisionStatus::Accepted)
        .collect();
    if accepted.is_empty() {
        return "No decisions recorded yet.".to_string();
    }
    let skip = accepted.len().saturating_sub(RECENT_DECISIONS);
    let lines: Vec<String> = accepted
        .iter()
        .skip(skip)
        .map(|record| format!("- {}: {}", record.summary, record.choice))
        .collect();
    lines.join("\n")
}

/// The panel the user's latest message was written from, if it was written
/// from one. Answers to questions are not messages the user wrote from a panel,
/// so they are passed over.
pub(crate) fn asked_from(records: &[TranscriptRecord]) -> Option<String> {
    messages(records)
        .into_iter()
        .rev()
        .find(|message| {
            message.role == Role::User && matches!(message.content, MessageContent::Text { .. })
        })
        .and_then(|message| message.panel)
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

/// What the `panels` block starts with.
pub(crate) const PANELS_HEAD: &str = "The workspace's panels, by id · title · version. read_panel \
    shows one whole (its file and assets); to change it, dispatch the \
    `panel_designer` and name its id; panel_versions lists the versions kept.";

/// What the `panels` block says when there are none.
pub(crate) const NO_PANELS: &str = "The workspace has no panels yet.";

/// The `panels` block: every panel in `workspace`, by id, with its title,
/// the version `version` gives it, where it is kept when that is this
/// machine only, and whether it is only proposed or its file is broken.
pub(crate) fn panels_block(
    workspace: &WorkspaceManifest,
    version: impl Fn(&str) -> Option<String>,
) -> String {
    if workspace.views.is_empty() {
        return NO_PANELS.to_string();
    }
    let lines: Vec<String> = workspace
        .views
        .iter()
        .map(|view| {
            let mut line = format!("- {} · {}", view.id, view.title);
            let notes = [
                version(&view.id).map(|hash| format!(" · {hash}")),
                (view.storage == panel::PanelStorage::Local).then(|| " · local".to_string()),
                (!view.accepted).then(|| " · proposed".to_string()),
                view.error
                    .as_ref()
                    .map(|_| " · its file is broken".to_string()),
            ];
            line.extend(notes.into_iter().flatten());
            line
        })
        .collect();
    format!("{PANELS_HEAD}\n{}", lines.join("\n"))
}

/// The `panel` block: which panel the user is asking from, with its title,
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
             {error}\nTo fix it, dispatch the `panel_designer` and name the panel \"{id}\" in the task.",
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

/// The line the `panel` block ends with when the panel `id` shows project
/// files: which ones, so a change to what the panel shows goes to them.
pub(crate) fn shown_files(id: &str, workspace: &WorkspaceManifest) -> String {
    let files: Vec<String> = workspace
        .views
        .iter()
        .filter(|view| view.id == id)
        .flat_map(|view| crate::panels::bound_files(&view.doc))
        .collect();
    match files.is_empty() {
        true => String::new(),
        false => format!("\nIt shows these project files: {}", files.join(", ")),
    }
}

/// The line the `panel` block ends with when the panel is at `version`.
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

/// The user's latest messages, oldest first: what a specialist is told the
/// user asked for.
pub(crate) fn latest_requests(records: &[TranscriptRecord]) -> String {
    let texts: Vec<String> = messages(records)
        .into_iter()
        .filter(|message| message.role == Role::User)
        .filter_map(|message| match message.content {
            MessageContent::Text { text } => Some(text),
            _ => None,
        })
        .collect();
    let skip = texts.len().saturating_sub(REQUEST_MESSAGES);
    texts[skip..].join("\n\n")
}

#[cfg(test)]
mod tests;
