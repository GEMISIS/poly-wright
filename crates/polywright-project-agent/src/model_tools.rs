//! `models-mcp`: the agent creator's model tools, served over MCP.
//!
//! Leviath runs a run's tools itself and has no tool a host answers, so the
//! tools reach the agent creator as an MCP server its graph declares
//! ([`polywright_agents::model_tools::with_model_tools`]): PolyWright's own
//! program, started by Leviath as `polywright models-mcp --desk <dir>`,
//! speaking MCP over stdio ([`serve`]). The desk is a folder the app makes
//! for one agent creator run, in the project's `.polywright/local/`:
//!
//! - `find_models` reads [`SNAPSHOT_FILE`], the catalog, the unfit marks
//!   and the mime registry's rows the app writes there before the run
//!   starts, and answers from it alone
//!   ([`polywright_core::capability::lookup`]);
//! - `register_mime_type` changes Leviath, which this process can't do, so
//!   it hands the request to the app the way the look desk does: it
//!   leaves `<n>.request.json` in [`REQUESTS_DIR`] and waits up to
//!   [`REGISTER_WAIT`] for `<n>.answer.json`. The app picks the request
//!   up, applies it under the user's autonomy setting, and leaves the
//!   answer.
//! - `check_design`, the design stage's validator, needs the app's whole
//!   design check (its kinds, the catalog, Leviath's validation), so it
//!   hands the submission over the same way, in [`DESIGNS_DIR`], and
//!   answers with the app's verdict. When the app doesn't answer in time
//!   the design passes: PolyWright checks it again when the run ends.
//! - `design_refusal` reads the last design the app refused, and its
//!   problems, from [`REFUSAL_FILE`], which the app writes as it refuses
//!   one (`write_refusal`). Leviath calls it as each stage starts, to
//!   fill the regions the creator's fix stage reads: a live setup run
//!   (magic-demo, 2026-11-10) resubmitted one refused design until its run
//!   ended, and the fix stage repairs exactly what the refusal listed.
//!   Leviath has no way for the app to write a run's region itself, so
//!   the desk serves it to Leviath's own seed call.
//!
//! Every file on the desk is written whole ([`write_atomic`]): the other
//! side polls for it, and must never read half of one.

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use polywright_agents::model_tools::{
    CHECK_DESIGN, DESIGN_REFUSAL, DESIGN_STAGE, FIND_MODELS, MODEL_SERVER, PART_ARG,
    REFUSAL_REGIONS, REGISTER_MIME_TYPE, STAGE_ARG, SUBMISSION, tool_specs,
};
use polywright_core::capability::lookup::{ModelSnapshot, Query};
use polywright_core::files::write_atomic;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::context_mcp::PROTOCOL;

/// PolyWright's subcommand that serves the model tools.
pub const COMMAND: &str = "models-mcp";

/// Where, in a project, each agent creator run's desk is made.
pub(crate) const DESKS_DIR: &str = ".polywright/local/model-tools";

/// The snapshot `find_models` answers from, in the desk.
pub const SNAPSHOT_FILE: &str = "snapshot.json";

/// Where, in the desk, registrations are asked for and answered.
pub const REQUESTS_DIR: &str = "register";

/// Where, in the desk, designs are sent to be checked and answered.
pub const DESIGNS_DIR: &str = "design";

/// The desk's last refused design and its problems, by the region each
/// fills ([`REFUSAL_REGIONS`]).
pub const REFUSAL_FILE: &str = "refusal.json";

/// How long a registration waits for the app's answer: within the two
/// minutes Leviath gives an MCP call.
pub const REGISTER_WAIT: Duration = Duration::from_secs(90);

/// How often a waiting registration looks for its answer.
pub const REGISTER_POLL: Duration = Duration::from_millis(250);

/// One agent creator run's desk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelDesk {
    /// Its folder.
    pub dir: PathBuf,
}

impl ModelDesk {
    /// The server's arguments for this desk.
    pub fn args(&self) -> Vec<String> {
        vec![
            COMMAND.to_string(),
            "--desk".to_string(),
            self.dir.display().to_string(),
        ]
    }

    /// Its snapshot's file.
    fn snapshot_file(&self) -> PathBuf {
        self.dir.join(SNAPSHOT_FILE)
    }

    /// The snapshot the app left, or why it can't be read.
    pub fn snapshot(&self) -> Result<ModelSnapshot, String> {
        let file = self.snapshot_file();
        let text = std::fs::read_to_string(&file)
            .map_err(|error| format!("PolyWright left no model snapshot to read ({error})."))?;
        serde_json::from_str(&text)
            .map_err(|error| format!("PolyWright's model snapshot doesn't read ({error})."))
    }

    /// Write `snapshot` for the server to read.
    pub fn write_snapshot(&self, snapshot: &ModelSnapshot) -> io::Result<()> {
        let text = serde_json::to_string_pretty(snapshot).expect("a snapshot is JSON");
        write_atomic(&self.snapshot_file(), text.as_bytes())
    }

    /// The file for request `id`, ending `suffix`.
    fn desk_file(&self, id: &str, suffix: &str) -> PathBuf {
        self.dir
            .join(REQUESTS_DIR)
            .join(format!("{id}.{suffix}.json"))
    }

    /// The file for design check `id`, ending `suffix`.
    fn design_file(&self, id: &str, suffix: &str) -> PathBuf {
        self.dir
            .join(DESIGNS_DIR)
            .join(format!("{id}.{suffix}.json"))
    }
}

/// A new request's id: unique to this process and moment, in the order
/// requests are made.
fn request_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{nanos:032}-{}", std::process::id())
}

/// The verdict that lets a design through unchecked.
fn passed() -> Value {
    json!({"ok": true})
}

/// A design check asked for on a desk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DesignRequest {
    /// Its id, which its answer is left under.
    pub(crate) id: String,
    /// The submission, as text.
    pub(crate) submission: String,
    /// The stage that submitted it: [`DESIGN_STAGE`] when the request
    /// doesn't say.
    pub(crate) stage: String,
}

/// The design checks asked for in `desk` that no answer answers yet, in
/// the order they were asked.
pub(crate) fn design_requests(desk: &ModelDesk) -> Vec<DesignRequest> {
    let entries = std::fs::read_dir(desk.dir.join(DESIGNS_DIR))
        .into_iter()
        .flatten();
    let mut asked: Vec<DesignRequest> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let id = name.strip_suffix(".request.json")?.to_string();
            let text = std::fs::read_to_string(entry.path()).ok()?;
            let request: Value = serde_json::from_str(&text).ok()?;
            let submission = request[SUBMISSION].as_str()?.to_string();
            let stage = request[STAGE_ARG].as_str().unwrap_or(DESIGN_STAGE);
            let answered = desk.design_file(&id, "answer").exists();
            (!answered).then(|| DesignRequest {
                id,
                submission,
                stage: stage.to_string(),
            })
        })
        .collect();
    asked.sort_by(|a, b| a.id.cmp(&b.id));
    asked
}

/// Keep `submission`, refused for `problems` (a line each), in `desk` as
/// its last refusal, for [`design_refusal`]. One that can't be written is
/// only logged: the fix stage then reads the refusal in its conversation
/// alone.
pub(crate) fn write_refusal(desk: &ModelDesk, submission: &str, problems: &str) {
    let [design, listed] = REFUSAL_REGIONS;
    let text = json!({ design: submission, listed: problems }).to_string();
    if let Err(error) = write_atomic(&desk.dir.join(REFUSAL_FILE), text.as_bytes()) {
        tracing::warn!(%error, "a refused design could not be kept for the fix stage");
    }
}

/// The answer to `design_refusal` with `args`: the part of `desk`'s last
/// refusal its [`PART_ARG`] names, empty while nothing was refused (which
/// leaves Leviath's region as it was), and whether it is an error.
pub fn design_refusal(desk: &ModelDesk, args: &Value) -> (String, bool) {
    let part = args[PART_ARG].as_str().unwrap_or_default();
    if !REFUSAL_REGIONS.contains(&part) {
        return (
            format!(
                "Pass {{\"{PART_ARG}\"}}: one of {}.",
                REFUSAL_REGIONS.join(", ")
            ),
            true,
        );
    }
    let kept = std::fs::read_to_string(desk.dir.join(REFUSAL_FILE)).unwrap_or_default();
    let refusal: Value = serde_json::from_str(&kept).unwrap_or_default();
    (
        refusal[part].as_str().unwrap_or_default().to_string(),
        false,
    )
}

/// Leave `verdict` on design check `id` in `desk`. One that can't be
/// written is only logged: the check then passes at its wait's end.
pub(crate) fn write_design_answer(desk: &ModelDesk, id: &str, verdict: &Value) {
    let text = verdict.to_string();
    if let Err(error) = write_atomic(&desk.design_file(id, "answer"), text.as_bytes()) {
        tracing::warn!(check = %id, %error, "a design check's answer could not be written");
    }
}

/// The verdict on the design submitted in `args` ([`SUBMISSION`], the
/// answer as text) for Leviath's validator tool: the app's, waited for up
/// to `wait` and read every `poll`, `{"ok": true}` or `{"ok": false,
/// "reason"}`; `{"ok": true}` when the app can't be asked or doesn't
/// answer, since PolyWright checks the design again when the run ends.
pub fn check_design(desk: &ModelDesk, args: &Value, wait: Duration, poll: Duration) -> Value {
    let submission = args[SUBMISSION].as_str().unwrap_or_default();
    let stage = args[STAGE_ARG].as_str().unwrap_or(DESIGN_STAGE);
    let id = request_id();
    let request = json!({ SUBMISSION: submission, STAGE_ARG: stage }).to_string();
    if write_atomic(&desk.design_file(&id, "request"), request.as_bytes()).is_err() {
        return passed();
    }
    let started = Instant::now();
    loop {
        let answer = std::fs::read_to_string(desk.design_file(&id, "answer")).ok();
        let verdict = answer.and_then(|text| serde_json::from_str::<Value>(&text).ok());
        if let Some(verdict) = verdict.filter(|verdict| verdict["ok"].is_boolean()) {
            return verdict;
        }
        if started.elapsed() >= wait {
            return passed();
        }
        std::thread::sleep(poll);
    }
}

/// What `register_mime_type` asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registration {
    /// The type, `type/subtype`.
    pub mime: String,
    /// What providers key their encoders on.
    pub family: String,
    /// Whether its files are UTF-8 text.
    pub is_text: bool,
    /// Its file extensions, without the dot.
    #[serde(default)]
    pub extensions: Vec<String>,
    /// What it is and how the agent knows.
    #[serde(default)]
    pub why: String,
    /// Whether the agent says the user said yes, when their autonomy setting
    /// asks first. Its word alone registers nothing: without a yes PolyWright
    /// saw, it makes the refusal final.
    #[serde(default)]
    pub user_confirmed: bool,
}

/// What the app answered a registration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registered {
    /// What to tell the agent.
    pub text: String,
    /// Whether it was refused or failed.
    #[serde(default)]
    pub error: bool,
}

/// The registrations asked for in `desk` that no answer answers yet, by id.
pub(crate) fn requests(desk: &ModelDesk) -> Vec<(String, Registration)> {
    let entries = std::fs::read_dir(desk.dir.join(REQUESTS_DIR))
        .into_iter()
        .flatten();
    let mut asked: Vec<(String, Registration)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let id = name.strip_suffix(".request.json")?.to_string();
            let text = std::fs::read_to_string(entry.path()).ok()?;
            let request: Registration = serde_json::from_str(&text).ok()?;
            let answered = desk.desk_file(&id, "answer").exists();
            (!answered).then_some((id, request))
        })
        .collect();
    asked.sort_by(|a, b| a.0.cmp(&b.0));
    asked
}

/// Leave `answer` to request `id` in `desk`. One that can't be written is
/// only logged: the request then stops waiting at [`REGISTER_WAIT`].
pub(crate) fn write_answer(desk: &ModelDesk, id: &str, answer: &Registered) {
    let text = serde_json::to_string_pretty(answer).expect("an answer is JSON");
    if let Err(error) = write_atomic(&desk.desk_file(id, "answer"), text.as_bytes()) {
        tracing::warn!(request = %id, %error, "a mime type registration's answer could not be written");
    }
}

/// Hand `registration` to the app through `desk` and wait up to `wait` for
/// its answer, reading every `poll`.
pub fn register(
    desk: &ModelDesk,
    registration: &Registration,
    wait: Duration,
    poll: Duration,
) -> Registered {
    let id = request_id();
    let text = serde_json::to_string_pretty(registration).expect("a registration is JSON");
    if let Err(error) = write_atomic(&desk.desk_file(&id, "request"), text.as_bytes()) {
        return Registered {
            text: format!("PolyWright couldn't be asked to register it ({error})."),
            error: true,
        };
    }
    let started = Instant::now();
    loop {
        let answer = std::fs::read_to_string(desk.desk_file(&id, "answer")).ok();
        if let Some(answer) = answer.and_then(|text| serde_json::from_str(&text).ok()) {
            return answer;
        }
        if started.elapsed() >= wait {
            return Registered {
                text: format!(
                    "PolyWright didn't answer in time, so {} is not registered. Say so in the \
                     design and carry on.",
                    registration.mime
                ),
                error: true,
            };
        }
        std::thread::sleep(poll);
    }
}

/// The answer to `find_models` with `args`, and whether it is an error.
pub fn find_models(desk: &ModelDesk, args: &Value) -> (String, bool) {
    let query: Query = match serde_json::from_value(args.clone()) {
        Ok(query) => query,
        Err(error) => {
            return (
                format!(
                    "Pass {{\"mime\", \"direction\": \"read\" or \"write\"}}, with \"purpose\" \
                     for media a stage makes ({error})."
                ),
                true,
            );
        }
    };
    match desk.snapshot() {
        Ok(snapshot) => (snapshot.find(&query).words(), false),
        Err(problem) => (problem, true),
    }
}

/// The answer to `register_mime_type` with `args`, and whether it is an
/// error, waiting up to `wait` for the app.
fn register_mime_type(desk: &ModelDesk, args: &Value, wait: Duration) -> (String, bool) {
    match serde_json::from_value::<Registration>(args.clone()) {
        Ok(registration) => {
            let answer = register(desk, &registration, wait, REGISTER_POLL);
            (answer.text, answer.error)
        }
        Err(error) => (
            format!(
                "Pass {{\"mime\", \"family\", \"is_text\", \"extensions\", \"why\"}} ({error})."
            ),
            true,
        ),
    }
}

/// Serve the model tools over MCP for `desk`: one JSON-RPC message per
/// line from `input`, each answer one line to `output`, until `input`
/// ends. A registration or a design check waits up to `wait` for the app.
///
/// # Errors
///
/// Reading `input` or writing `output` failed.
pub fn serve(
    desk: &ModelDesk,
    wait: Duration,
    input: impl BufRead,
    output: &mut dyn Write,
) -> io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(answer) = answer(desk, wait, &line) {
            writeln!(output, "{answer}")?;
            output.flush()?;
        }
    }
    Ok(())
}

/// The answer to the JSON-RPC message `line`; `None` for a notification.
fn answer(desk: &ModelDesk, wait: Duration, line: &str) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Some(failure(Value::Null, -32700, "not JSON"));
    };
    let id = message.get("id")?.clone();
    let params = &message["params"];
    let called = |(text, error): (String, bool)| {
        Ok(json!({"content": [{"type": "text", "text": text}], "isError": error}))
    };
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => Ok(json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or(PROTOCOL),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": MODEL_SERVER, "version": env!("CARGO_PKG_VERSION")}
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tool_specs()})),
        "tools/call" if params["name"] == FIND_MODELS => {
            called(find_models(desk, &params["arguments"]))
        }
        "tools/call" if params["name"] == REGISTER_MIME_TYPE => {
            called(register_mime_type(desk, &params["arguments"], wait))
        }
        "tools/call" if params["name"] == CHECK_DESIGN => {
            let verdict = check_design(desk, &params["arguments"], wait, REGISTER_POLL);
            called((verdict.to_string(), false))
        }
        "tools/call" if params["name"] == DESIGN_REFUSAL => {
            called(design_refusal(desk, &params["arguments"]))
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

/// The desk for a new agent creator run in the project at `root`.
pub(crate) fn new_desk(root: &Path) -> ModelDesk {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let name = format!("{nanos}-{}", std::process::id());
    ModelDesk {
        dir: root.join(DESKS_DIR).join(name),
    }
}

#[cfg(test)]
mod tests;
