//! The well-known `application/vnd.pipeui.*+json` types: their names,
//! their JSON Schemas (2020-12), and serde structs for reading and writing
//! them.
//!
//! Elements accept these so a transform, command or source can feed a
//! table, chart, badge or progress bar without agreeing on a shape first.
//! An accepted plain `application/json` also takes every one of them (the
//! `+json` rule in [`crate::mime`]).

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod subject;
mod surface;

pub use subject::{SUBJECT, SUBJECT_PARAM, Subject, keys_of};
pub use surface::{
    Cursor, KeyKind, KeyMod, PixelFormat, PointerButton, PointerKind, Profile, SURFACE,
    SURFACE_INPUT, SURFACE_SIZE, SURFACE_STATE, SurfaceDescriptor, SurfaceInput, SurfaceProblem,
    SurfaceSize, SurfaceState, SurfaceStatus, WheelUnit,
};

/// Rows and columns, for `table`.
pub const TABLE: &str = "application/vnd.pipeui.table+json";
/// Named numeric series over shared labels, for `chart`.
pub const SERIES: &str = "application/vnd.pipeui.series+json";
/// A level and a short text, for `badge`.
pub const STATUS: &str = "application/vnd.pipeui.status+json";
/// A fraction done (or indeterminate) and a label, for `progress`.
pub const PROGRESS: &str = "application/vnd.pipeui.progress+json";
/// A command's run state, from its `state` port.
pub const RUN: &str = "application/vnd.pipeui.run+json";
/// How a command exited, from its `exit` port.
pub const EXIT: &str = "application/vnd.pipeui.exit+json";
/// A discrete UI event: a click, a link, a selection, a timer tick.
pub const EVENT: &str = "application/vnd.pipeui.event+json";
/// A list of project files, from a `files` source.
pub const FILES: &str = "application/vnd.pipeui.files+json";
/// One project file by path, for media `src` ports and change events.
pub const FILE_REF: &str = "application/vnd.pipeui.file-ref+json";
/// An error with an optional pointer and hint.
pub const ERROR: &str = "application/vnd.pipeui.error+json";
/// Something to open, for an `open` sink ([`crate::open::OpenRequest`]).
pub const OPEN: &str = "application/vnd.pipeui.open+json";
/// Nodes, edges and groups, for `graph`.
pub const GRAPH: &str = "application/vnd.pipeui.graph+json";
/// Items nested in folders, for `tree`.
pub const TREE: &str = "application/vnd.pipeui.tree+json";

/// Every well-known type, in a stable order.
pub const ALL: [&str; 18] = [
    TABLE,
    SERIES,
    STATUS,
    PROGRESS,
    RUN,
    EXIT,
    EVENT,
    FILES,
    FILE_REF,
    ERROR,
    OPEN,
    GRAPH,
    TREE,
    SUBJECT,
    SURFACE,
    SURFACE_INPUT,
    SURFACE_SIZE,
    SURFACE_STATE,
];

/// The icons a [`TreeItem`] may name; a host draws its own where it has
/// one.
pub const TREE_ICONS: [&str; 8] = [
    "folder",
    "file",
    "file-code",
    "file-text",
    "file-data",
    "file-config",
    "file-image",
    "file-media",
];

/// The JSON Schema of a well-known type, by its media type (essence only).
pub fn schema(mime: &str) -> Option<Value> {
    let schema = match mime {
        TABLE => table_schema(),
        SERIES => series_schema(),
        STATUS => status_schema(),
        PROGRESS => progress_schema(),
        RUN => run_schema(),
        EXIT => titled(EXIT, exit_schema()),
        EVENT => event_schema(),
        FILES => files_schema(),
        FILE_REF => titled(FILE_REF, file_ref_schema()),
        ERROR => error_schema(),
        OPEN => titled(OPEN, open_schema()),
        GRAPH => graph_schema(),
        TREE => tree_schema(),
        SUBJECT => subject::subject_schema(),
        SURFACE => surface::surface_schema(),
        SURFACE_INPUT => surface::input_schema(),
        SURFACE_SIZE => surface::size_schema(),
        SURFACE_STATE => surface::state_schema(),
        _ => return None,
    };
    Some(schema)
}

/// Wraps `body` with the draft and a title.
fn titled(title: &str, mut body: Value) -> Value {
    body["$schema"] = json!("https://json-schema.org/draft/2020-12/schema");
    body["title"] = json!(title);
    body
}

/// The schema of [`TABLE`].
fn table_schema() -> Value {
    titled(
        TABLE,
        json!({
            "type": "object",
            "required": ["rows"],
            "properties": {
                "columns": {"type": "array", "items": {
                    "type": "object", "required": ["key"],
                    "properties": {
                        "key": {"type": "string"},
                        "label": {"type": "string"},
                        "type": {"enum": ["text", "number", "bool", "date", "status", "code"]},
                        "align": {"enum": ["start", "center", "end"]}
                    }
                }},
                "rows": {"type": "array", "items": {"type": ["object", "array"]}}
            }
        }),
    )
}

/// The schema of [`SERIES`].
fn series_schema() -> Value {
    titled(
        SERIES,
        json!({
            "type": "object",
            "required": ["series"],
            "properties": {
                "labels": {"type": "array", "items": {"type": ["string", "number"]}},
                "series": {"type": "array", "items": {
                    "type": "object", "required": ["name", "values"],
                    "properties": {
                        "name": {"type": "string"},
                        "values": {"type": "array", "items": {"type": ["number", "null"]}}
                    }
                }},
                "x_label": {"type": "string"},
                "y_label": {"type": "string"}
            }
        }),
    )
}

/// The schema of [`STATUS`].
fn status_schema() -> Value {
    titled(
        STATUS,
        json!({
            "type": "object",
            "required": ["level", "text"],
            "properties": {
                "level": {"enum": ["ok", "info", "warn", "error", "pending", "unknown"]},
                "text": {"type": "string"},
                "detail": {"type": "string"}
            }
        }),
    )
}

/// The schema of [`PROGRESS`].
fn progress_schema() -> Value {
    titled(
        PROGRESS,
        json!({
            "type": "object",
            "properties": {
                "value": {"type": ["number", "null"], "minimum": 0, "maximum": 1},
                "label": {"type": "string"}
            }
        }),
    )
}

/// The schema of [`RUN`].
fn run_schema() -> Value {
    titled(
        RUN,
        json!({
            "type": "object",
            "required": ["state"],
            "properties": {
                "state": {"enum": ["idle", "awaiting_approval", "queued", "running",
                                   "succeeded", "failed", "cancelled", "denied"]},
                "run": {"type": "integer", "minimum": 0},
                "started_ms": {"type": "integer"},
                "ended_ms": {"type": "integer"},
                "message": {"type": "string"},
                "exit": exit_schema()
            }
        }),
    )
}

/// The schema of [`EXIT`].
fn exit_schema() -> Value {
    json!({
        "type": "object",
        "required": ["success"],
        "properties": {
            "code": {"type": ["integer", "null"]},
            "success": {"type": "boolean"},
            "cancelled": {"type": "boolean"},
            "timed_out": {"type": "boolean"},
            "duration_ms": {"type": "integer", "minimum": 0}
        }
    })
}

/// The schema of [`EVENT`].
fn event_schema() -> Value {
    titled(
        EVENT,
        json!({
            "type": "object",
            "required": ["type"],
            "properties": {
                "type": {"type": "string"},
                "modifiers": {"type": "object", "properties": {
                    "shift": {"type": "boolean"}, "ctrl": {"type": "boolean"},
                    "alt": {"type": "boolean"}, "meta": {"type": "boolean"}
                }},
                "hit": {},
                "href": {"type": "string"},
                "value": {}
            }
        }),
    )
}

/// The schema of [`FILES`].
fn files_schema() -> Value {
    titled(
        FILES,
        json!({
            "type": "object",
            "required": ["files"],
            "properties": {"files": {"type": "array", "items": file_ref_schema()}}
        }),
    )
}

/// The schema of [`FILE_REF`].
fn file_ref_schema() -> Value {
    json!({
        "type": "object",
        "required": ["path"],
        "properties": {
            "path": {"type": "string"},
            "mime": {"type": "string"},
            "size": {"type": "integer", "minimum": 0},
            "modified_ms": {"type": "integer"},
            "change": {"enum": ["created", "modified", "removed", "renamed"]},
            "from": {"type": "string"}
        }
    })
}

/// The schema of [`ERROR`].
fn error_schema() -> Value {
    titled(
        ERROR,
        json!({
            "type": "object",
            "required": ["message"],
            "properties": {
                "message": {"type": "string"},
                "code": {"type": "string"},
                "pointer": {"type": "string"},
                "hint": {"type": "string"},
                "node": {"type": "string"},
                "port": {"type": "string"},
                "errors": {"type": "array", "items": {
                    "type": "object", "required": ["pointer", "message"],
                    "properties": {"pointer": {"type": "string"}, "message": {"type": "string"}}
                }}
            }
        }),
    )
}

/// The schema of [`OPEN`]: any target; each target's own fields are
/// checked when it is opened ([`crate::open::OpenTarget::schema`]).
fn open_schema() -> Value {
    json!({
        "type": "object",
        "required": ["target"],
        "properties": {
            "target": {"type": "string"},
            "id": {"type": "string"},
            "path": {"type": "string"},
            "line": {"type": "integer", "minimum": 1},
            "column": {"type": "integer", "minimum": 1}
        }
    })
}

/// The schema of [`GRAPH`].
fn graph_schema() -> Value {
    let id = json!({"type": "string", "minLength": 1});
    let node = json!({
        "type": "object",
        "required": ["id", "label"],
        "properties": {
            "id": id, "label": {"type": "string"}, "text": {"type": "string"},
            "group": {"type": "string"},
            "shape": {"enum": ["rect", "round", "stadium", "circle", "diamond", "hexagon",
                               "cylinder", "subroutine"]},
            "style": {"type": "object", "properties": {
                "fill": {"type": "string"}, "stroke": {"type": "string"}
            }},
            "position": {"type": "object", "required": ["x", "y"], "properties": {
                "x": {"type": "number"}, "y": {"type": "number"}
            }},
            "data": {},
            "actions": {"type": "array", "items": {
                "type": "object", "required": ["id", "label"],
                "properties": {"id": {"type": "string"}, "label": {"type": "string"}}
            }},
            "open": open_schema(),
            "locked": {"type": "boolean"},
            "deletable": {"type": "boolean"}
        }
    });
    let edge = json!({
        "type": "object",
        "required": ["from", "to"],
        "properties": {
            "id": {"type": "string"}, "from": id, "to": id, "label": {"type": "string"},
            "style": {"type": "object", "properties": {
                "line": {"enum": ["solid", "dashed", "dotted", "thick"]},
                "arrows": {"enum": ["none", "end", "start", "both"]}
            }},
            "data": {},
            "deletable": {"type": "boolean"}
        }
    });
    let group = json!({
        "type": "object",
        "required": ["id"],
        "properties": {"id": id, "label": {"type": "string"}, "parent": {"type": "string"}}
    });
    titled(
        GRAPH,
        json!({
            "type": "object",
            "required": ["nodes"],
            "properties": {
                "direction": {"enum": ["LR", "TD", "RL", "BT"]},
                "nodes": {"type": "array", "items": node},
                "edges": {"type": "array", "items": edge},
                "groups": {"type": "array", "items": group}
            }
        }),
    )
}

/// The schema of [`TREE`]. Items nest through `$defs/item`, as deep as
/// validation follows a reference (64 levels).
fn tree_schema() -> Value {
    let item = json!({
        "type": "object",
        "required": ["id", "label"],
        "properties": {
            "id": {"type": "string", "minLength": 1},
            "label": {"type": "string"},
            "icon": {"enum": TREE_ICONS},
            "detail": {"type": "string"},
            "badge": {"type": "string"},
            "open": open_schema(),
            "expanded": {"type": "boolean"},
            "children": {"type": "array", "items": {"$ref": "#/$defs/item"}}
        }
    });
    titled(
        TREE,
        json!({
            "type": "object",
            "required": ["items"],
            "properties": {"items": {"type": "array", "items": {"$ref": "#/$defs/item"}}},
            "$defs": {"item": item}
        }),
    )
}

/// A column of a [`Table`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Column {
    /// The row member (object rows) or index as a string (array rows).
    pub key: String,
    /// The heading; the key when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// How cells are drawn: text, number, bool, date, status or code.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// start, center or end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
}

/// [`TABLE`]. Columns default to the first object row's keys.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Table {
    /// The columns, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<Column>,
    /// Objects keyed by column, or arrays in column order.
    pub rows: Vec<Value>,
}

/// One series of a [`Series`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeriesLine {
    /// Its legend name.
    pub name: String,
    /// One value per label; `null` is a gap.
    pub values: Vec<Option<f64>>,
}

/// [`SERIES`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Series {
    /// The x-axis labels, shared by every series.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<Value>,
    /// The series.
    pub series: Vec<SeriesLine>,
    /// The x-axis title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_label: Option<String>,
    /// The y-axis title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y_label: Option<String>,
}

/// A [`Status`]'s level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Healthy.
    Ok,
    /// Neutral information.
    Info,
    /// Needs attention.
    Warn,
    /// Broken.
    Error,
    /// Not known yet; in progress.
    Pending,
    /// Not known.
    Unknown,
}

/// [`STATUS`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// How it is.
    pub level: Level,
    /// A short label: "12 failing".
    pub text: String,
    /// A longer explanation, shown on hover.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// [`PROGRESS`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Progress {
    /// The fraction done, 0 to 1; `None` is indeterminate.
    #[serde(default)]
    pub value: Option<f64>,
    /// What is in progress.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// A command run's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    /// Not running.
    #[default]
    Idle,
    /// Waiting for the user to approve it.
    AwaitingApproval,
    /// Waiting for an earlier run to finish (`on_busy: queue`).
    Queued,
    /// Running.
    Running,
    /// Exited with success.
    Succeeded,
    /// Exited with failure, or could not start.
    Failed,
    /// Cancelled by the user or a restart.
    Cancelled,
    /// The user or the autonomy policy refused it.
    Denied,
}

impl RunState {
    /// Whether a process is (or may soon be) running: the `busy` a button
    /// shows.
    pub fn is_busy(self) -> bool {
        matches!(self, Self::AwaitingApproval | Self::Queued | Self::Running)
    }
}

/// [`RUN`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Run {
    /// Where it is.
    pub state: RunState,
    /// The run's id, once it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<u64>,
    /// When it started, wall-clock ms since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_ms: Option<u64>,
    /// When it ended, wall-clock ms since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_ms: Option<u64>,
    /// Why it failed or was denied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// How it exited, once it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit: Option<Exit>,
}

/// [`EXIT`]: how a command ended.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Exit {
    /// The exit code; `None` when a signal ended it.
    #[serde(default)]
    pub code: Option<i32>,
    /// Whether it succeeded (code 0, not cancelled or timed out).
    pub success: bool,
    /// Whether it was cancelled.
    #[serde(default)]
    pub cancelled: bool,
    /// Whether its `timeout_s` ended it.
    #[serde(default)]
    pub timed_out: bool,
    /// How long it ran.
    #[serde(default)]
    pub duration_ms: u64,
}

/// Which modifier keys were held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Modifiers {
    /// Shift.
    #[serde(default)]
    pub shift: bool,
    /// Control.
    #[serde(default)]
    pub ctrl: bool,
    /// Alt / Option.
    #[serde(default)]
    pub alt: bool,
    /// Command (macOS) / Windows key.
    #[serde(default)]
    pub meta: bool,
}

/// [`EVENT`]: what an element's `click`, `select` or `link` port, and a
/// timer's `tick`, emit.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Event {
    /// What happened: `click`, `select`, `link`, `tick`, `open`, `ready`.
    #[serde(rename = "type")]
    pub kind: String,
    /// The modifier keys held, for pointer events.
    #[serde(default)]
    pub modifiers: Modifiers,
    /// What was hit, where meaningful: `{"row": 3}` (table),
    /// `{"series": 0, "index": 5}` (chart), `{"name": "arm"}` (model3d),
    /// `{"index": 2, "label": "Logs"}` (tabs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit: Option<Value>,
    /// The link followed (markdown `link`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub href: Option<String>,
    /// Any value the event carries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

impl Event {
    /// An event of `kind` with nothing else.
    pub fn new(kind: &str) -> Self {
        Self {
            kind: kind.to_owned(),
            ..Self::default()
        }
    }
}

/// How a [`FileRef`] changed, in a `changed` event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Change {
    /// It appeared.
    Created,
    /// Its content changed.
    Modified,
    /// It went away.
    Removed,
    /// It moved here from `from`.
    Renamed,
}

/// [`FILE_REF`]: one project file.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FileRef {
    /// The project path.
    pub path: String,
    /// Its media type, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    /// Its size in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// When it last changed, wall-clock ms since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_ms: Option<u64>,
    /// How it changed, in a change event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<Change>,
    /// Where it was before a rename.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

/// [`FILES`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Files {
    /// The files, sorted by path.
    pub files: Vec<FileRef>,
}

/// One item of a [`Tree`]: a leaf, or a folder when it has `children`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TreeItem {
    /// What selects it and keeps its fold; unique in the tree.
    pub id: String,
    /// What its row says.
    pub label: String,
    /// One of [`TREE_ICONS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Quieter text after the label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// A short tag at the row's end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    /// What it opens ([`OPEN`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<Value>,
    /// Whether it starts open, for a folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expanded: Option<bool>,
    /// Its items, which make it a folder (an empty list too).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<TreeItem>>,
}

/// [`TREE`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Tree {
    /// The top level, in order.
    pub items: Vec<TreeItem>,
}

/// One field's problem in an [`ErrorInfo`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldError {
    /// A JSON Pointer into the value.
    pub pointer: String,
    /// What is wrong.
    pub message: String,
}

/// [`ERROR`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ErrorInfo {
    /// What went wrong.
    pub message: String,
    /// A diagnostic code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// A JSON Pointer to the cause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pointer: Option<String>,
    /// How to fix it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// The node it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
    /// The port it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    /// Per-field problems (a form's validation errors).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<FieldError>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mime::Mime;

    #[test]
    fn every_type_parses_and_has_a_schema() {
        for name in ALL {
            let mime = Mime::parse(name).unwrap();
            assert!(mime.is_json(), "{name}");
            assert_eq!(mime.to_string(), name);
            let schema = schema(name).unwrap();
            assert_eq!(schema["type"], "object", "{name}");
            assert_eq!(schema["title"], name);
        }
        assert_eq!(schema("application/json"), None);
    }

    #[test]
    fn structs_read_the_documented_shapes() {
        let table: Table = serde_json::from_value(
            json!({"rows": [{"a": 1}], "columns": [{"key": "a", "type": "number"}]}),
        )
        .unwrap();
        assert_eq!(table.columns[0].kind.as_deref(), Some("number"));
        let series: Series =
            serde_json::from_value(json!({"series": [{"name": "pass", "values": [1, null]}]}))
                .unwrap();
        assert_eq!(series.series[0].values, vec![Some(1.0), None]);
        let status: Status =
            serde_json::from_value(json!({"level": "warn", "text": "2 failing"})).unwrap();
        assert_eq!(status.level, Level::Warn);
        let run: Run = serde_json::from_value(json!({"state": "awaiting_approval"})).unwrap();
        assert!(run.state.is_busy() && !RunState::Succeeded.is_busy());
        let event = Event::new("click");
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            json!({"type": "click", "modifiers": {"shift": false, "ctrl": false, "alt": false, "meta": false}})
        );
        let files: Files = serde_json::from_value(
            json!({"files": [{"path": "a", "change": "renamed", "from": "b"}]}),
        )
        .unwrap();
        assert_eq!(files.files[0].change, Some(Change::Renamed));
        let error: ErrorInfo = serde_json::from_value(
            json!({"message": "m", "errors": [{"pointer": "/a", "message": "x"}]}),
        )
        .unwrap();
        assert_eq!(error.errors.len(), 1);
        let tree: Tree = serde_json::from_value(json!({"items": [
            {"id": "src", "label": "src", "children": [{"id": "src/a.rs", "label": "a.rs"}]}
        ]}))
        .unwrap();
        assert_eq!(tree.items[0].children.as_ref().map(Vec::len), Some(1));
        assert_eq!(Progress::default().value, None);
        assert_eq!(Exit::default().code, None);
    }

    #[test]
    fn a_subject_is_a_key_and_its_record() {
        let item = json!({"key": "shot/a", "fields": {"name": "A"}});
        let given = Subject::of(&json!({"key": "shot/a", "item": item})).unwrap();
        assert_eq!(given.key, "shot/a");
        assert_eq!(given.fields(), json!({"name": "A"}));
        // A record with a key is its own item.
        assert_eq!(Subject::of(&item).unwrap().item, item);
        assert_eq!(given.keys, None);
        let listed = Subject::of(&json!({"key": "shot/a", "keys": ["shot/a", 3, "shot/b"]}));
        assert_eq!(
            listed.unwrap().keys,
            Some(vec!["shot/a".to_owned(), "shot/b".to_owned()])
        );
        // Keys that are not a list say nothing of the list.
        let unlisted = Subject::of(&json!({"key": "shot/a", "keys": "all"}));
        assert_eq!(unlisted.unwrap().keys, None);
        let bare = Subject::of(&json!(" shot/b ")).unwrap();
        assert_eq!((bare.key.as_str(), bare.fields()), ("shot/b", json!({})));
        for none in [
            json!(null),
            json!({"key": null, "item": null}),
            json!({"key": "  "}),
            json!({}),
            json!(3),
        ] {
            assert_eq!(Subject::of(&none), None, "{none}");
        }
    }
}
