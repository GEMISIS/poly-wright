//! Turning PolyWright's requests into Leviath's GraphQL variables.
//!
//! Optional fields are left out rather than sent as `null`: `@oneOf` inputs
//! refuse an explicit null.

use std::collections::BTreeSet;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use polywright_backend::{AttachmentContent, InteractionAnswer, TaskAttachment, TaskRequest};
use polywright_core::TaskId;
use serde_json::{Map, Value, json};

use crate::ops::{EVENT_TYPES, Resume};

/// The metadata key every run PolyWright starts carries its task id under.
pub const TASK_KEY: &str = "polywright.task";
/// The metadata key for the window that started a run.
pub const WINDOW_KEY: &str = "polywright.window";

/// The tools an unattended task may use without asking: Leviath's two file
/// writers, which it confines to the run's workdir (the task's workspace).
/// Everything else, `shell` above all, still asks, and the question reaches
/// the user as a `NeedsInput`: a command can reach past the task's branch.
pub const UNATTENDED_TOOLS: [&str; 2] = ["write_file", "edit_file"];

/// The names of the inputs `graph` declares (`[[graph.inputs]]`).
pub fn declared_inputs(graph: &Value) -> BTreeSet<String> {
    graph
        .get("inputs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|input| input.get("name").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// A text input entry.
fn text_input(name: &str, text: &str) -> Value {
    json!({ "name": name, "value": { "text": text } })
}

/// The non-empty items, one per line.
fn lines(items: &[String]) -> String {
    items
        .iter()
        .map(|item| item.trim())
        .filter(|item| !item.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The `inputs` of a spawn.
///
/// `task` holds the title and the instructions, for a graph that declares
/// it or declares no inputs at all. `constraints` and
/// `acceptance` hold one item per line, and each context block (`project`,
/// `request`, `items`...) goes to the input of its own name. Every piece of
/// context a specialist gets is a declared, named input: nothing is folded
/// into the task text. Leviath refuses an input a graph does not declare,
/// and so does this, before anything starts, naming the graph and the input.
/// Empty values are left out, declared or not.
pub fn spawn_inputs(request: &TaskRequest) -> Result<Vec<Value>, String> {
    let declared = declared_inputs(&request.graph);
    let task: Vec<String> = [&request.title, &request.instructions]
        .iter()
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect();
    let mut parts = vec![
        ("constraints".to_string(), lines(&request.constraints)),
        ("acceptance".to_string(), lines(&request.acceptance)),
    ];
    parts.extend(
        request
            .context
            .iter()
            .map(|(name, text)| (name.clone(), text.trim().to_string())),
    );
    // The task goes in `task`, unless the graph declares inputs and that
    // is not one of them: an installed agent that takes its work otherwise.
    let declares = request.graph.get("inputs").is_none() || declared.contains("task");
    let mut inputs = match declares {
        true => vec![text_input("task", &task.join("\n\n"))],
        false => Vec::new(),
    };
    for (name, text) in parts.into_iter().filter(|(_, text)| !text.is_empty()) {
        if name == "task" || !declared.contains(&name) {
            let graph = request.graph["title"]
                .as_str()
                .unwrap_or(&request.specialist);
            return Err(format!(
                "The \"{graph}\" graph declares no input named \"{name}\", so it cannot be \
                 given that context. Declare the input (with a region it binds to) in the graph."
            ));
        }
        inputs.push(text_input(&name, &text));
    }
    Ok(inputs)
}

/// The `request` variable of `spawnRun`, sent under the idempotency `key`.
pub fn spawn_request(request: &TaskRequest, window: &str, key: &str) -> Result<Value, String> {
    let mut metadata = request.metadata.clone();
    metadata.insert(TASK_KEY.to_string(), request.task.0.clone());
    metadata.insert(WINDOW_KEY.to_string(), window.to_string());
    let metadata: Vec<Value> = metadata
        .iter()
        .map(|(key, value)| json!({ "key": key, "value": value }))
        .collect();
    let mut spawn = Map::new();
    // An installed blueprint whose graph is exactly the request's starts by
    // its name, pinned to the revision PolyWright checked; any other graph
    // goes inline.
    let source = match &request.blueprint {
        Some(blueprint) => {
            json!({ "blueprint": { "name": blueprint.name, "digest": blueprint.digest } })
        }
        None => json!({ "graph": request.graph }),
    };
    spawn.insert("source".into(), source);
    spawn.insert("inputs".into(), Value::Array(spawn_inputs(request)?));
    spawn.insert(
        "workdir".into(),
        Value::String(request.workdir.to_string_lossy().into_owned()),
    );
    if !request.attachments.is_empty() {
        let attached = request.attachments.iter().map(spawn_attachment).collect();
        spawn.insert("attachments".into(), Value::Array(attached));
    }
    if let Some(launch) = launch(request) {
        spawn.insert("launch".into(), launch);
    }
    // The key names this one spawn, so sending it again after an answer was
    // lost starts nothing new: Leviath answers with the run the first one
    // started. It is never the task id alone, because one task starts
    // several runs (a planner, then its builders), each under its own key.
    spawn.insert(
        "delivery".into(),
        json!({ "metadata": metadata, "idempotencyKey": key }),
    );
    Ok(Value::Object(spawn))
}

/// The fields every attachment write shares: its type, the region it goes
/// in and its caption, each left out when it has none.
fn placed(attachment: &TaskAttachment) -> Map<String, Value> {
    let mut write = Map::new();
    write.insert("mimeType".into(), json!(attachment.mime));
    if let Some(region) = &attachment.region {
        write.insert("region".into(), json!({ "name": region }));
    }
    if let Some(caption) = &attachment.caption {
        write.insert("caption".into(), json!(caption));
    }
    write
}

/// One `SpawnAttachmentWrite`: a file in the task's workspace by its path,
/// or the bytes themselves, base64 encoded.
pub fn spawn_attachment(attachment: &TaskAttachment) -> Value {
    let content = match &attachment.content {
        AttachmentContent::Path(path) => json!({ "path": path }),
        AttachmentContent::Bytes(bytes) => json!({ "base64": BASE64.encode(bytes) }),
    };
    let mut write = placed(attachment);
    write.insert("name".into(), json!(attachment.name));
    write.insert("content".into(), content);
    Value::Object(write)
}

/// The `attachments` of `sendMessage`, which takes files in the run's
/// working directory alone: an attachment held as bytes is refused, saying
/// which.
pub fn message_attachments(attachments: &[TaskAttachment]) -> Result<Vec<Value>, String> {
    attachments
        .iter()
        .map(|attachment| match &attachment.content {
            AttachmentContent::Path(path) => {
                let mut write = placed(attachment);
                write.insert("name".into(), json!(attachment.name));
                write.insert("path".into(), json!(path));
                Ok(Value::Object(write))
            }
            AttachmentContent::Bytes(_) => Err(format!(
                "\"{}\" can't go with a message: Leviath takes a message's files only from \
                 the task's own folder",
                attachment.name
            )),
        })
        .collect()
}

/// The `launch` of a spawn: how much of the run goes ahead without the
/// user, or `None` (left out, never null) when they answer everything.
///
/// Only a user who chose to let agents run commands without asking gets
/// `unattended: { all: true }`, which waives every prompt, the shell's
/// included. Otherwise an unattended task allows just the file writers
/// ([`UNATTENDED_TOOLS`]), and any task the tools its request names in
/// `allow`, which the user already confirmed.
pub fn launch(request: &TaskRequest) -> Option<Value> {
    if request.run_without_asking {
        return Some(json!({ "unattended": { "all": true } }));
    }
    let mut allow: Vec<&str> = Vec::new();
    if request.unattended {
        allow.extend(UNATTENDED_TOOLS);
    }
    allow.extend(request.allow.iter().map(String::as_str));
    (!allow.is_empty()).then(|| json!({ "allow": allow }))
}

/// The run filter that names `task`'s runs.
///
/// The `status` condition looks redundant and is not: Leviath re-checks a
/// subscription's filter on a status frame only when the filter names a field
/// a status frame can change. Naming `status` makes a run that is spawned
/// after the subscription opened join it on its first status frame.
pub fn task_filter(task: &TaskId) -> Value {
    json!({
        "metadata": { "some": { "key": { "eq": TASK_KEY }, "value": { "eq": task.0 } } },
        "status": { "isNull": false },
    })
}

/// The filter that names every run below `run`, at any depth.
pub(crate) fn below(run: &str) -> Value {
    json!({ "ancestorIds": { "has": run } })
}

/// The filter that names the runs below `run` that are still going.
pub fn running_below(run: &str) -> Value {
    let mut filter = below(run);
    filter["status"] = json!({ "notIn": TERMINAL });
    filter
}

/// The statuses a run never leaves, in Leviath's words.
const TERMINAL: [&str; 4] = ["COMPLETE", "COMPLETE_INTERACTIVE", "ERROR", "CANCELLED"];

/// The variables of the `runEvents` subscription for `task`, whose run is
/// `run` once Leviath has named it.
///
/// The subscription takes in sub-agents as they spawn, but Leviath decides
/// which runs it covers when it opens, and a run spawned before then carries
/// none of the task's metadata. So once the run is known, the filter names
/// the runs below it too, and a reconnect still hears its sub-agents end.
///
/// `resume`, where an earlier subscription got to, asks for the frames the
/// server kept since; left out, the stream starts at the present.
pub fn events_variables(task: &TaskId, run: Option<&str>, resume: Option<&Resume>) -> Value {
    let filter = match run {
        Some(run) => json!({ "or": [task_filter(task), below(run)] }),
        None => task_filter(task),
    };
    let mut variables = json!({ "filter": filter, "types": EVENT_TYPES });
    if let Some(resume) = resume {
        variables["since"] = json!(resume.seq);
        variables["serverInstance"] = json!(resume.server_instance);
    }
    variables
}

/// The filter that names the runs in `ids`.
pub fn ids_filter<'a>(ids: impl IntoIterator<Item = &'a String>) -> Value {
    let ids: Vec<&String> = ids.into_iter().collect();
    json!({ "id": { "in": ids } })
}

/// The `answer` of `answerInteraction`. A choice is sent as its zero-based
/// place in `options`, the question's own list; one that is not in it is
/// refused here. An option goes by its word (`allow`, `allow-stage`,
/// `allow-run`, `deny`, `deny-feedback`), with its feedback only when it
/// has some: Leviath takes feedback beside a refusal alone.
pub fn answer_write(answer: &InteractionAnswer, options: &[String]) -> Result<Value, String> {
    match answer {
        InteractionAnswer::Option { id, feedback: None } => Ok(json!({ "option": { "id": id } })),
        InteractionAnswer::Option {
            id,
            feedback: Some(feedback),
        } => Ok(json!({ "option": { "id": id, "feedback": feedback } })),
        InteractionAnswer::Approve => Ok(json!({ "approve": { "scope": "ONCE" } })),
        InteractionAnswer::Deny { feedback: None } => Ok(json!({ "deny": {} })),
        InteractionAnswer::Deny {
            feedback: Some(feedback),
        } => Ok(json!({ "deny": { "feedback": feedback } })),
        InteractionAnswer::Choice(label) => match options.iter().position(|o| o == label) {
            Some(index) => Ok(json!({ "choice": index })),
            None => Err(format!(
                "\"{label}\" is not one of the options ({})",
                options.join(", ")
            )),
        },
        InteractionAnswer::Text(text) => Ok(json!({ "text": text })),
    }
}

#[cfg(test)]
#[path = "inputs_tests.rs"]
mod tests;
