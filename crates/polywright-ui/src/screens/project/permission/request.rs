//! A specialist's request, read for the permission dialog: for a tool
//! approval, what the agent would do in plain words and the exact command
//! or arguments; for a question, its words and options.
//!
//! The project service writes a tool approval's prompt as the task
//! runner's question, a line naming the tool and what it would do, and a
//! line saying what Allow does:
//!
//! ```text
//! Allow tool call: `shell` - `npm pkg set devDependencies.vite=… && npm i…`?
//! shell: npm pkg set devDependencies.vite=^5.4.0 && npm install && npm test
//! Approve runs "shell: npm pkg set devDependencies.vite=^5.4.0 && npm install && npm test" once
//! ```
//!
//! Either line may be cut short, so the longer reading of the arguments
//! wins; the request's own whole call, when it has one, wins over both
//! ([`read_call`]). A prompt without these lines is a question, shown as it
//! is.

use polywright_core::ToolCall;

use crate::model::tasks;

/// What kind of thing a tool does, as far as the dialog can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToolKind {
    /// Runs a command in a shell.
    Command,
    /// Writes a whole file.
    Write,
    /// Changes part of a file.
    Edit,
    /// Anything else.
    Other,
}

impl ToolKind {
    /// What the code block holding its arguments is called.
    pub(crate) fn arguments_label(self) -> &'static str {
        match self {
            Self::Command => "Command",
            Self::Write | Self::Edit => "File",
            Self::Other => "Details",
        }
    }
}

/// A tool the agent asks to use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Action {
    /// The tool's name, as the task runner gave it, such as `shell`.
    pub(crate) tool: String,
    /// What kind of tool it is.
    pub(crate) kind: ToolKind,
    /// What it would do, in plain words, such as "Run a command in your
    /// project".
    pub(crate) what: String,
    /// The exact command or arguments, when the request says.
    pub(crate) arguments: Option<String>,
}

/// A request, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Request {
    /// The tool it would use, for a tool approval.
    pub(crate) action: Option<Action>,
    /// The request's other words: the question, or what the agent said
    /// about the tool.
    pub(crate) text: String,
    /// The options it offers.
    pub(crate) options: Vec<String>,
    /// What Allow chooses among the options.
    pub(crate) approve: Option<String>,
    /// Whether it asks for an answer in words, which Allow sends.
    pub(crate) words: bool,
}

/// Read `prompt`.
pub(crate) fn read(prompt: &str) -> Request {
    let ask = tasks::ask(prompt);
    let runs = prompt
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with(APPROVE_RUNS))
        .and_then(tasks::quoted)
        .map(|runs| runs.trim().to_string());
    let mut header = None;
    let mut summary = None;
    let mut text = Vec::new();
    for line in ask.text.lines() {
        let trimmed = line.trim();
        // What Allow does is on its button.
        if trimmed.starts_with(APPROVE) {
            continue;
        }
        if runs.as_deref() == Some(trimmed) {
            summary = Some(split_summary(trimmed));
            continue;
        }
        match tool_call(trimmed) {
            Some(call) if header.is_none() => header = Some(call),
            _ => text.push(line),
        }
    }
    let action = summary.or(header).map(|(tool, from_line)| {
        let quoted = header_arguments(&ask.text);
        let arguments = longer(from_line, quoted);
        let kind = kind(&tool);
        Action {
            what: what(kind, &tool),
            tool,
            kind,
            arguments,
        }
    });
    let options = ask.options;
    let approve = ask.approve.filter(|_| !options.is_empty());
    let words = prompt
        .lines()
        .any(|line| line.trim().starts_with(APPROVE_SENDS));
    Request {
        action,
        text: text.join("\n").trim().to_string(),
        options,
        approve,
        words,
    }
}

/// Read `prompt`, with the whole call it is about when the request has
/// it: the call's arguments, as they are, replace the cut-down reading of
/// them from the prompt's lines, which stay the one-line summary.
pub(crate) fn read_call(prompt: &str, call: Option<&ToolCall>) -> Request {
    let mut request = read(prompt);
    if let (Some(action), Some(call)) = (&mut request.action, call)
        && !call.arguments.trim().is_empty()
    {
        action.arguments = Some(call.arguments.clone());
    }
    request
}

/// How the line saying what Allow does for a tool starts.
const APPROVE_RUNS: &str = "Approve runs";

/// How the line saying Allow sends the note as the answer starts.
const APPROVE_SENDS: &str = "Approve sends your note";

/// How any line saying what Allow does starts.
const APPROVE: &str = "Approve ";

/// A summary line, `tool: arguments`, split; a bare tool name has none.
fn split_summary(line: &str) -> (String, Option<String>) {
    match line.split_once(": ") {
        Some((tool, arguments)) => (tool.trim().to_string(), Some(arguments.trim().to_string())),
        None => (line.to_string(), None),
    }
}

/// The task runner's question about a tool call, such as ``Allow tool call:
/// `shell` - `npm test`?``: the tool and its arguments, the first two
/// quoted spans.
fn tool_call(line: &str) -> Option<(String, Option<String>)> {
    if !line.to_ascii_lowercase().contains("tool call") {
        return None;
    }
    let mut spans = line.split('`').skip(1).step_by(2);
    let tool = spans.next()?.trim().to_string();
    let arguments = spans.next().map(|span| span.trim().to_string());
    (!tool.is_empty()).then_some((tool, arguments))
}

/// The arguments quoted in the task runner's question, if `text` has it.
fn header_arguments(text: &str) -> Option<String> {
    text.lines().find_map(|line| tool_call(line.trim())?.1)
}

/// The fuller of two readings of the same arguments: either may be cut
/// short with an ellipsis.
fn longer(one: Option<String>, other: Option<String>) -> Option<String> {
    let bare = |text: &String| {
        text.trim_end_matches(['…', '.', '?'])
            .trim()
            .chars()
            .count()
    };
    match (one, other) {
        (Some(one), Some(other)) if bare(&other) > bare(&one) => Some(other),
        (one, other) => one.or(other).filter(|text| !text.trim().is_empty()),
    }
}

/// What kind of tool `tool` is, by its name: the last part of a
/// namespaced name such as `mcp__files__write_file`, in any case.
pub(crate) fn kind(tool: &str) -> ToolKind {
    let name = tool
        .rsplit(['.', '/', ':'])
        .next()
        .unwrap_or(tool)
        .rsplit("__")
        .next()
        .unwrap_or(tool)
        .to_ascii_lowercase()
        .replace('-', "_");
    match name.as_str() {
        "shell" | "bash" | "sh" | "zsh" | "terminal" | "exec" | "execute" | "run_command"
        | "run_shell" | "run_shell_command" | "shell_command" | "command" => ToolKind::Command,
        "write" | "write_file" | "create_file" | "file_write" | "save_file" => ToolKind::Write,
        "edit"
        | "edit_file"
        | "file_edit"
        | "multi_edit"
        | "multiedit"
        | "str_replace"
        | "str_replace_editor"
        | "str_replace_based_edit_tool"
        | "apply_patch"
        | "patch" => ToolKind::Edit,
        _ => ToolKind::Other,
    }
}

/// What using a tool of `kind`, named `tool`, does, in plain words.
pub(crate) fn what(kind: ToolKind, tool: &str) -> String {
    match kind {
        ToolKind::Command => "Run a command in your project".to_string(),
        ToolKind::Write => "Write a file".to_string(),
        ToolKind::Edit => "Edit a file".to_string(),
        ToolKind::Other => format!("Use the {tool} tool"),
    }
}

#[cfg(test)]
mod tests;
