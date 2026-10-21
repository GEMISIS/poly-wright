//! `check_panel`: the panel builders' own check, the one PolyWright runs on
//! their panels as they land, for them to run before they submit.
//!
//! Leviath runs a run's tools itself, and has no tool a host answers, so the
//! check reaches the builders as an MCP server their graph declares
//! ([`with_check_tool`]): PolyWright's own program, started by Leviath as
//! `polywright panel-check-mcp --work <workspace> --project <root> --storage
//! <committed|local>`, speaking MCP over stdio ([`serve`]). Its one tool,
//! [`TOOL`], takes the panel exactly as the builder will submit it, checks
//! it with PolyWright's own panel check against its assets as the project
//! will hold them once it lands, and answers with the
//! whole report: every error, warning and hint, each at its JSON pointer.
//! It only reads.
//!
//! Which assets land is told here from the files alone, the way the write
//! fence tells them: the server has no landing engine.
//! PolyWright checks the panel again when it lands, against what the
//! engine says lands, so this check is the builder's help, never the gate.

use std::collections::BTreeSet;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use polywright_core::panel::PanelStorage;
use serde_json::{Value, json};

use crate::PanelValidator;
use crate::fence::asset_allowed;
use crate::generate::storage_word;
use crate::panel_assets::panel_folder;
use crate::panels::checked_with_report;
use crate::pipeline::{LandingAssets, panel_file};

/// The server's name, which Leviath puts before its tool's.
pub const SERVER: &str = "polywright";

/// The check's tool, as the server names it.
pub const TOOL: &str = "check_panel";

/// PolyWright's subcommand that serves the check.
pub const COMMAND: &str = "panel-check-mcp";

/// The MCP version answered when a client offers none.
pub const PROTOCOL: &str = "2024-11-05";

/// What the tool answers for a panel that checks.
pub const CLEAN: &str = "Clean: it checks as PolyWright will check it when it lands. Submit it \
    exactly as you checked it.";

/// What the tool answers before the report of a panel that does not check.
pub const NOT_CLEAN: &str = "Not clean yet: fix every error below (each pointer says where), \
    then check it again before you submit.";

/// The program Leviath starts the check from: this one, or the AppImage it
/// came in; `polywright` on the `PATH` when neither can be told.
pub fn own_program() -> PathBuf {
    let image = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let program = image.or_else(|| std::env::current_exe().ok());
    program.unwrap_or(PathBuf::from(PROGRAM))
}

/// PolyWright's program, by name.
pub const PROGRAM: &str = "polywright";

/// Where panels are kept, by the word [`CheckSite::args`] gives it.
pub fn storage_of(word: &str) -> Option<PanelStorage> {
    match word {
        "committed" => Some(PanelStorage::Committed),
        "local" => Some(PanelStorage::Local),
        _ => None,
    }
}

/// The tool's name as a builder's stage lists it: `<server>__<tool>`.
pub fn tool_name() -> String {
    format!("{SERVER}__{TOOL}")
}

/// Where a check reads a panel's assets from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckSite {
    /// The task's workspace, where the builder writes.
    pub work: PathBuf,
    /// The project, which holds what the workspace does not change.
    pub project: PathBuf,
    /// Where the run keeps its panels.
    pub storage: PanelStorage,
}

impl CheckSite {
    /// The server's arguments for this site, after [`COMMAND`].
    pub fn args(&self) -> Vec<String> {
        vec![
            COMMAND.to_string(),
            "--work".to_string(),
            self.work.display().to_string(),
            "--project".to_string(),
            self.project.display().to_string(),
            "--storage".to_string(),
            storage_word(self.storage).to_string(),
        ]
    }
}

/// The report on the panel `panel` (`{id, title, description, pipeui}`) at
/// `site`, and whether it is an error: as PolyWright will check it when it
/// lands.
pub fn check(validate: &PanelValidator, site: &CheckSite, panel: &Value) -> (String, bool) {
    let content = panel.to_string();
    let assets = |id: &str| {
        let landing = landing(&site.work, site.storage, id);
        LandingAssets::new(&site.work, &site.project, site.storage, id, Some(&landing))
    };
    match checked_with_report(validate, &content, assets) {
        Ok((panel, report)) if report.warnings.is_empty() => {
            (format!("{}: {CLEAN}", panel.id), false)
        }
        Ok((panel, report)) => (
            format!("{}: {CLEAN} Worth fixing first:\n{report}", panel.id),
            false,
        ),
        Err((id, why)) => (format!("{id}: {NOT_CLEAN}\n{why}"), true),
    }
}

/// The files in the panel `id`'s folder, kept in `storage`, in the
/// workspace at `work` that would land, by path in the project: regular
/// files of an allowed type within their caps.
fn landing(work: &Path, storage: PanelStorage, id: &str) -> BTreeSet<String> {
    let folder = panel_folder(work, storage, id);
    let prefix = panel_file(storage, id);
    let prefix = prefix.trim_end_matches(".json");
    let mut found = BTreeSet::new();
    let mut dirs = vec![folder.clone()];
    while let Some(dir) = dirs.pop() {
        let entries = std::fs::read_dir(&dir).into_iter().flatten().flatten();
        for path in entries.map(|entry| entry.path()) {
            if path.is_dir() && !path.is_symlink() {
                dirs.push(path);
            } else if asset_allowed(&path)
                && let Ok(rest) = path.strip_prefix(&folder)
            {
                let parts: Vec<String> = rest
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect();
                found.insert(format!("{prefix}/{}", parts.join("/")));
            }
        }
    }
    found
}

/// The tool as `tools/list` describes it.
pub fn tool_spec() -> Value {
    json!({
        "name": TOOL,
        "description": "Check your panel as PolyWright will check it when it lands: its \
            document against the panel format and the assets you wrote, running each \
            transform's inline tests. Pass the panel exactly as you will submit it. Answers \
            that it is clean, or every error, warning and hint at its JSON pointer.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "id": {"type": "string", "description": "The panel's id, as your brief gives it."},
                "title": {"type": "string", "description": "Its title."},
                "description": {"type": "string", "description": "What it is for, in a line."},
                "pipeui": {"type": "object", "description": "The panel document."}
            },
            "required": ["id", "title", "pipeui"]
        }
    })
}

/// Serve the check over MCP: one JSON-RPC message per line from `input`,
/// each answer one line to `output`, until `input` ends.
///
/// # Errors
///
/// Reading `input` or writing `output` failed.
pub fn serve(
    validate: &PanelValidator,
    site: &CheckSite,
    input: impl BufRead,
    output: &mut dyn Write,
) -> io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(answer) = answer(validate, site, &line) {
            writeln!(output, "{answer}")?;
            output.flush()?;
        }
    }
    Ok(())
}

/// The answer to the JSON-RPC message `line`; `None` for a notification.
fn answer(validate: &PanelValidator, site: &CheckSite, line: &str) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Some(failure(Value::Null, -32700, "not JSON"));
    };
    let id = message.get("id")?.clone();
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => Ok(json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or(PROTOCOL),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": SERVER, "version": env!("CARGO_PKG_VERSION")}
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": [tool_spec()]})),
        "tools/call" if params["name"] == TOOL => {
            let (text, error) = check(validate, site, &params["arguments"]);
            Ok(json!({"content": [{"type": "text", "text": text}], "isError": error}))
        }
        "tools/call" => Err((-32602, format!("there is no tool {}", params["name"]))),
        method => Err((-32601, format!("there is no method {method:?}"))),
    };
    Some(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, message)) => failure(id, code, &message),
    })
}

/// A JSON-RPC error answer to `id`.
fn failure(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// `graph`, a panel builder's, with the check: its server, started from
/// the program `program` for `site`, its tool on the stages that build or
/// check panels, and allowed there without asking.
pub fn with_check_tool(graph: &mut Value, program: &Path, site: &CheckSite) {
    graph["mcp_servers"] = json!([{
        "name": SERVER,
        "command": program.display().to_string(),
        "args": site.args(),
    }]);
    let tool = tool_name();
    graph["tool_permissions"][&tool] = json!("allow");
    let stages = graph["stages"].as_array_mut().into_iter().flatten();
    for stage in stages.filter(|stage| CHECKING_STAGES.contains(&stage["name"].as_str())) {
        if let Some(tools) = stage.get_mut("tools").and_then(Value::as_array_mut) {
            tools.push(json!(tool));
        }
    }
}

/// The panel builder's stages that are given the check.
const CHECKING_STAGES: [Option<&str>; 2] = [
    Some(polywright_backend::tools::PANEL_BUILDER_STAGE),
    Some("check"),
];

#[cfg(test)]
mod tests;
