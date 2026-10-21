//! The panel document: `.polywright/panels/<id>.json` with a `"pipeui": 1`
//! marker, its assets in `.polywright/panels/<id>/{transforms,web,schemas}/`.
//!
//! ```json
//! {
//!   "pipeui": 1, "id": "test-health", "title": "Test health",
//!   "schemas": {"history": {"type": "array"}},
//!   "ui": {"kind": "column", "children": [
//!     {"kind": "button", "id": "run", "label": "Run tests"},
//!     {"kind": "badge", "id": "status"},
//!     {"kind": "log", "id": "log", "height": 240}
//!   ]},
//!   "sources": {"history": {"kind": "state", "initial": []}},
//!   "transforms": {"summarize": {"kind": "js", "src": "transforms/summarize.js",
//!     "in": {"report": "application/json", "history": "application/json; schema=history"},
//!     "out": {"status": "application/vnd.pipeui.status+json"},
//!     "fire": ["report"]}},
//!   "commands": {"jest": {"argv": ["npm", "test", "--", "--json"], "category": "check"}},
//!   "sinks": {},
//!   "pipes": [
//!     {"from": "run.click", "to": "jest.run"},
//!     {"from": "jest.stderr", "to": "log.append"},
//!     {"from": "jest.stdout", "to": "summarize.report", "collect": true},
//!     {"from": "history.value", "to": "summarize.history"},
//!     {"from": "summarize.status", "to": "status.value"}
//!   ]
//! }
//! ```
//!
//! # Nodes and ports
//!
//! Elements with an `id`, sources, transforms, commands and sinks share one
//! id namespace ([`crate::path::is_node_id`]). A pipe end is a [`PortRef`],
//! `"node.port"`; the `from` end names a port the node emits, the `to` end
//! one it accepts (the two are separate namespaces, so `text_input` both
//! accepts and emits `value`). The fixed ports of sources, commands and
//! sinks are in [`crate::catalog::nodes`]; elements' are in the catalog;
//! transforms and webviews declare theirs.
//!
//! # Parsing
//!
//! These types are the parsed form. [`parse`] reads them with serde, which
//! gives a working parser and pins the JSON shape; the checker
//! ([`crate::compile::check`]) walks the raw JSON first for precise
//! diagnostics (unknown keys, did-you-mean), as serde can't.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::diag::{Code, Diagnostic, Report};
use crate::host::{CategoryName, CommandCategory, Storage};
use crate::mime::Mime;
use crate::path::{ProjectPath, is_node_id};
use crate::payload::{ContentHash, PortMode};
use crate::pointer;

/// The marker key every pipeui document has.
pub const MARKER: &str = "pipeui";

/// The document version this crate reads.
pub const VERSION: u64 = 1;

/// A trigger's default `min_interval_ms`: the feedback-loop guard for a
/// command that rewrites the files that trigger it.
pub const DEFAULT_MIN_INTERVAL_MS: u64 = 1000;

/// A whole panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    /// Always [`VERSION`].
    pub pipeui: u64,
    /// The panel id ([`crate::path::is_panel_id`]); the file is `<id>.json`.
    pub id: String,
    /// The panel's title.
    pub title: String,
    /// What the panel is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The kinds of the host's records the panel edits, by the names the
    /// host gives them: what agents choosing a panel read. The core only
    /// keeps them; the host checks the names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edits: Vec<String>,
    /// Named JSON Schema 2020-12 definitions, referenced by
    /// `application/json; schema=<name>` and by forms.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub schemas: BTreeMap<String, Value>,
    /// The element tree.
    pub ui: Element,
    /// Where values come from, by node id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sources: BTreeMap<String, Source>,
    /// What reshapes values, by node id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub transforms: BTreeMap<String, Transform>,
    /// What runs, by node id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub commands: BTreeMap<String, Command>,
    /// Where values go, by node id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sinks: BTreeMap<String, Sink>,
    /// The connections.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pipes: Vec<Pipe>,
}

/// Whether `value` claims to be a pipeui document (has the marker key), so
/// a panel watcher can skip anything else silently.
pub fn is_pipeui(value: &Value) -> bool {
    value.get(MARKER).is_some()
}

/// Parse `text` as a document. Errors are coarse (serde's message at the
/// document root); [`crate::compile::check`] gives precise ones.
pub fn parse(text: &str) -> Result<Document, Report> {
    let value: Value = serde_json::from_str(text).map_err(|e| {
        single(Diagnostic::new(
            Code::Json,
            "",
            format!("the panel is not valid JSON: {e}"),
        ))
    })?;
    parse_value(&value)
}

/// Parse an already-decoded document; see [`parse`].
pub fn parse_value(value: &Value) -> Result<Document, Report> {
    if value.get(MARKER).and_then(Value::as_u64) != Some(VERSION) {
        return Err(single(
            Diagnostic::new(Code::Version, "", "the panel has no \"pipeui\": 1 marker")
                .with_hint("start the document with {\"pipeui\": 1, ...}"),
        ));
    }
    Document::deserialize(value).map_err(|e| {
        single(Diagnostic::new(
            Code::WrongType,
            "",
            format!("the panel doesn't have the expected shape: {e}"),
        ))
    })
}

/// A report holding one error.
fn single(diagnostic: Diagnostic) -> Report {
    let mut report = Report::new();
    report.error(diagnostic);
    report
}

// ── Elements ─────────────────────────────────────────────────────────────────

/// One element in the tree: a catalog `kind`, its props, and children.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Element {
    /// The catalog kind: `column`, `button`, `table`...
    pub kind: String,
    /// The node id; needed only when a pipe or param names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Child elements, for containers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Element>,
    /// A webview's declared ports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ports: Option<DeclaredPorts>,
    /// Every other key: the kind's props, checked against the catalog.
    #[serde(flatten)]
    pub props: Map<String, Value>,
}

impl Element {
    /// Visit this element and every descendant depth-first, each with its
    /// JSON Pointer (`at` is this element's own, such as `/ui`).
    pub fn walk(&self, at: &str, visit: &mut dyn FnMut(&str, &Element)) {
        visit(at, self);
        for (index, child) in self.children.iter().enumerate() {
            let at = pointer::push(&pointer::push(at, "children"), &index.to_string());
            child.walk(&at, visit);
        }
    }

    /// A prop's value.
    pub fn prop(&self, name: &str) -> Option<&Value> {
        self.props.get(name)
    }
}

/// Ports a node declares for itself (webviews and live-view commands;
/// transforms use `in`/`out` directly).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DeclaredPorts {
    /// What it accepts.
    #[serde(rename = "in", default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<String, PortDecl>,
    /// What it emits.
    #[serde(rename = "out", default, skip_serializing_if = "BTreeMap::is_empty")]
    pub outputs: BTreeMap<String, PortDecl>,
}

/// A declared port: a media type, written alone (`"application/json"`) for
/// a required value port, or as `{"mime", "mode", "optional"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "PortDeclRepr", into = "PortDeclRepr")]
pub struct PortDecl {
    /// What it carries; `schema=<name>` names a schema in `schemas`.
    pub mime: Mime,
    /// How it delivers.
    pub mode: PortMode,
    /// For an input: whether a transform may run before it has a value.
    pub optional: bool,
}

impl PortDecl {
    /// A required value port of `mime`.
    pub fn value(mime: Mime) -> Self {
        Self {
            mime,
            mode: PortMode::Value,
            optional: false,
        }
    }
}

/// The JSON forms of a [`PortDecl`].
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum PortDeclRepr {
    /// `"application/json"`.
    Short(Mime),
    /// `{"mime": "text/plain", "mode": "stream"}`.
    Full {
        /// The media type.
        mime: Mime,
        /// The mode.
        #[serde(default)]
        mode: PortMode,
        /// Whether optional.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        optional: bool,
    },
}

impl From<PortDeclRepr> for PortDecl {
    fn from(repr: PortDeclRepr) -> Self {
        match repr {
            PortDeclRepr::Short(mime) => Self::value(mime),
            PortDeclRepr::Full {
                mime,
                mode,
                optional,
            } => Self {
                mime,
                mode,
                optional,
            },
        }
    }
}

impl From<PortDecl> for PortDeclRepr {
    fn from(decl: PortDecl) -> Self {
        if decl.mode == PortMode::Value && !decl.optional {
            Self::Short(decl.mime)
        } else {
            Self::Full {
                mime: decl.mime,
                mode: decl.mode,
                optional: decl.optional,
            }
        }
    }
}

// ── Port references ──────────────────────────────────────────────────────────

/// One end of a pipe: `"node.port"`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PortRef {
    /// The node id.
    pub node: String,
    /// The port name.
    pub port: String,
}

impl PortRef {
    /// `node.port`, each part a valid id; the message says what is wrong.
    pub fn parse(text: &str) -> Result<Self, String> {
        let Some((node, port)) = text.split_once('.') else {
            return Err(format!(
                "{text:?} is not a port reference; write \"node.port\", such as \"run.click\""
            ));
        };
        for (what, id) in [("node", node), ("port", port)] {
            if !is_node_id(id) {
                return Err(format!(
                    "{text:?} has the {what} {id:?}, which is not an id: 1-64 lowercase \
                     letters, digits, \"-\" and \"_\", starting with a letter"
                ));
            }
        }
        Ok(Self {
            node: node.to_owned(),
            port: port.to_owned(),
        })
    }

    /// `node.port` from parts.
    pub fn new(node: &str, port: &str) -> Self {
        Self {
            node: node.to_owned(),
            port: port.to_owned(),
        }
    }
}

impl fmt::Display for PortRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.node, self.port)
    }
}

impl FromStr for PortRef {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl TryFrom<String> for PortRef {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<PortRef> for String {
    fn from(port: PortRef) -> Self {
        port.to_string()
    }
}

// ── Sources ──────────────────────────────────────────────────────────────────

/// Where values come from. Ports: [`crate::catalog::nodes::source_emits`],
/// or a host source's catalog's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(remote = "Self", tag = "kind", rename_all = "snake_case")]
pub enum Source {
    /// One project file, re-read when it changes. Emits `value` (its
    /// content), `exists` and `changed`.
    File {
        /// The file.
        path: ProjectPath,
        /// Its type; from the extension when absent. A JSON file may name a
        /// schema: `application/json; schema=deploy-config`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mime: Option<Mime>,
        /// The value `value` carries while the file doesn't exist.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<Value>,
    },
    /// A listing of project files. Emits `value` (`files+json`) and
    /// `changed`.
    Files {
        /// Paths or globs.
        globs: Vec<String>,
    },
    /// A persisted JSON value, written by a `state` sink with the same key.
    /// Emits `value`.
    State {
        /// The key; the node id when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
        /// Local (default) or shared.
        #[serde(default)]
        storage: Storage,
        /// The project file the value belongs to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attach: Option<ProjectPath>,
        /// The value before anything is stored.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        initial: Option<Value>,
        /// A schema in `schemas` the value follows.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schema: Option<String>,
    },
    /// A periodic tick. Emits `tick`.
    Timer {
        /// The period.
        every_ms: u64,
        /// Whether to tick once at open too.
        #[serde(default)]
        immediate: bool,
    },
    /// The panel itself. Emits `open` (once, when its engine starts or
    /// reloads) and `visible` (whether it is on screen).
    Panel {},
    /// A source the host adds ([`crate::catalog::HostKind`]), with the
    /// fields and ports the host's catalog declares for its kind.
    #[serde(skip)]
    Host(HostNode),
}

impl Serialize for Source {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Host(node) => node.serialize(serializer),
            core => Self::serialize(core, serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Source {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Raw::deserialize(deserializer).and_then(|raw| {
            let core = crate::catalog::shape::SOURCES;
            tagged_node(raw.0, core, Self::deserialize, Self::Host)
                .map_err(serde::de::Error::custom)
        })
    }
}

/// A source or sink as written, before its kind says how to read it.
#[derive(Deserialize)]
#[serde(transparent)]
struct Raw(Value);

/// A source or sink of a kind the host adds: its `kind` and the rest of its
/// fields as written, which the checker holds to the host's declaration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostNode {
    /// The host's kind.
    pub kind: String,
    /// Every other field.
    #[serde(flatten)]
    pub config: Map<String, Value>,
    /// For a sink, what acting on a value does, from the catalog's
    /// declaration of its kind ([`crate::catalog::HostKind::category`]):
    /// never written, filled in by the compiler.
    #[serde(skip)]
    pub category: Option<CommandCategory>,
}

/// Read a source or sink: a core kind (one of `core`) as `core_node`
/// reads it, so a core node that doesn't fit stays an error saying why;
/// any other kind as the host's, through `host`.
fn tagged_node<T>(
    value: Value,
    core: &[crate::catalog::shape::Variant],
    core_node: fn(Value) -> Result<T, serde_json::Error>,
    host: fn(HostNode) -> T,
) -> Result<T, serde_json::Error> {
    let kind = value.get("kind").and_then(Value::as_str);
    match kind {
        Some(kind) if !core.iter().any(|variant| variant.kind == kind) => {
            HostNode::deserialize(value).map(host)
        }
        _ => core_node(value),
    }
}

impl Source {
    /// The state key a `state` source reads, given its node id.
    pub fn state_key<'a>(&'a self, node: &'a str) -> Option<&'a str> {
        match self {
            Self::State { key, .. } => Some(key.as_deref().unwrap_or(node)),
            _ => None,
        }
    }
}

// ── Transforms ───────────────────────────────────────────────────────────────

/// What reshapes values: JS, a wasm component, or a builtin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    /// Which engine runs it.
    #[serde(flatten)]
    pub engine: TransformEngine,
    /// Its input ports. Required for `js` and `wasm`; a builtin's own
    /// ([`crate::builtins::Builtin::inputs`]) when empty, filled in by the
    /// compiler.
    #[serde(rename = "in", default)]
    pub inputs: BTreeMap<String, PortDecl>,
    /// Its output ports, like `inputs`.
    #[serde(rename = "out", default)]
    pub outputs: BTreeMap<String, PortDecl>,
    /// The inputs whose new values run it; the others are sampled. Every
    /// input when absent. It never runs until each non-optional input has
    /// a value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fire: Option<Vec<String>>,
    /// `value` (default) or `lines`.
    #[serde(default)]
    pub mode: TransformMode,
    /// Raised resource limits.
    #[serde(default, skip_serializing_if = "Limits::is_default")]
    pub limits: Limits,
    /// Inline tests, run at check time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<TransformTest>,
    /// Passed to the transform's `init`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<Value>,
}

/// Which engine runs a transform: `{"kind": "js", "src": ...}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TransformEngine {
    /// JavaScript in the bundled engine.
    Js {
        /// The script, relative to the panel folder (`transforms/x.js`).
        src: String,
    },
    /// A precompiled `pipeui:transform` component.
    Wasm {
        /// The component, relative to the panel folder.
        src: String,
    },
    /// One of the core's builtins.
    Builtin {
        /// Its name (`to-series`, `pick`...).
        name: String,
    },
}

/// How a transform is invoked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransformMode {
    /// Once per firing, with every input's latest value (latest-wins: one
    /// in flight, one pending).
    #[default]
    Value,
    /// On batches of whole lines from its one stream input (up to 512 per
    /// call; older lines dropped with a warning past that).
    Lines,
}

/// A transform's resource limits; absent fields take the defaults, and
/// every field is clamped to its hard cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Limits {
    /// Instructions of fuel per call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fuel: Option<u64>,
    /// Wall time per call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_ms: Option<u64>,
    /// Linear memory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u64>,
    /// Output per call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_mb: Option<u64>,
}

/// [`Limits`] with defaults filled in and caps applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedLimits {
    /// Fuel per call.
    pub fuel: u64,
    /// Wall time per call, in ms.
    pub time_ms: u64,
    /// Memory, in bytes.
    pub memory_bytes: u64,
    /// Output per call, in bytes.
    pub output_bytes: u64,
}

impl Limits {
    /// The defaults.
    pub const DEFAULT: ResolvedLimits = ResolvedLimits {
        fuel: 1_000_000_000,
        time_ms: 2_000,
        memory_bytes: 64 << 20,
        output_bytes: 16 << 20,
    };

    /// The most a panel may raise each limit to.
    pub const CAP: ResolvedLimits = ResolvedLimits {
        fuel: 10_000_000_000,
        time_ms: 30_000,
        memory_bytes: 512 << 20,
        output_bytes: 64 << 20,
    };

    /// Whether nothing is set (for serialization).
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The limits to run with.
    pub fn resolve(&self) -> ResolvedLimits {
        let pick = |set: Option<u64>, default: u64, cap: u64| set.unwrap_or(default).min(cap);
        let mb = |set: Option<u64>| set.map(|mb| mb.saturating_mul(1 << 20));
        ResolvedLimits {
            fuel: pick(self.fuel, Self::DEFAULT.fuel, Self::CAP.fuel),
            time_ms: pick(self.time_ms, Self::DEFAULT.time_ms, Self::CAP.time_ms),
            memory_bytes: pick(
                mb(self.memory_mb),
                Self::DEFAULT.memory_bytes,
                Self::CAP.memory_bytes,
            ),
            output_bytes: pick(
                mb(self.output_mb),
                Self::DEFAULT.output_bytes,
                Self::CAP.output_bytes,
            ),
        }
    }
}

/// One inline transform test: inputs in, expected outputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransformTest {
    /// What it checks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// A value per input port (`lines` for a lines-mode transform).
    pub inputs: BTreeMap<String, TestValue>,
    /// The outputs expected; ports not listed aren't checked.
    pub expect: BTreeMap<String, TestValue>,
}

/// A literal in a test, written `{"json": ...}`, `{"text": "..."}` or
/// `{"lines": [...]}`, as a JS transform returns its outputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TestValue {
    /// A JSON value.
    Json(Value),
    /// Text.
    Text(String),
    /// Lines of a stream.
    Lines(Vec<String>),
}

// ── Commands ─────────────────────────────────────────────────────────────────

/// A process a panel runs, under the project's autonomy rules. Ports:
/// accepts `run`, `cancel`; emits `stdout`, `stderr`, `output`, `exit`,
/// `state` ([`crate::catalog::nodes`]); with `surface`, its live-view ports
/// and declared `ports` too.
///
/// `argv` items and `env` values may hold `{param}` placeholders (`{{` and
/// `}}` are literal braces); `argv[0]` is always a literal, nothing ever
/// runs through a shell, and a param never makes an argument start with
/// `-` (an option) unless it is a negative number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    /// What the approval strip calls it; its id when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The program and its arguments.
    pub argv: Vec<String>,
    /// The working directory; the project root when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<ProjectPath>,
    /// Variables added to the inherited environment.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// Values sampled at run time for the placeholders.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, Param>,
    /// What it does, which decides whether it asks first.
    pub category: CategoryName,
    /// When to kill it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_s: Option<u64>,
    /// What a trigger does while it is running.
    #[serde(default)]
    pub on_busy: OnBusy,
    /// Ports that run it, besides pipes into `run`: each is the same as a
    /// pipe `{from, to: "<id>.run", min_interval_ms, debounce_ms}`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub triggers: Vec<Trigger>,
    /// That the app renders live into a `live_view`: adds the `surface`,
    /// `title` and `cursor` ports it emits and the `input` and `size` it
    /// accepts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<SurfaceOptions>,
    /// The app's own data ports (only with `surface`): what the panel sends
    /// it and what it emits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ports: Option<DeclaredPorts>,
}

/// How long an app has to connect after its process starts, when
/// [`SurfaceOptions::connect_timeout_s`] is absent.
pub const DEFAULT_CONNECT_TIMEOUT_S: u64 = 20;

/// A command's live view: how its frames may travel and what happens
/// while the panel is hidden or the app crashes.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SurfaceOptions {
    /// The frame paths to try, in order; `gpu` then `file` when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<ProfileChoice>,
    /// The most frames a second the view shows; the display's rate when
    /// absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_fps: Option<u32>,
    /// What a hidden panel does to the app.
    #[serde(default)]
    pub hidden: Hidden,
    /// Whether a crashed app starts again.
    #[serde(default)]
    pub restart: Restart,
    /// How long the app has to connect ([`DEFAULT_CONNECT_TIMEOUT_S`]
    /// when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect_timeout_s: Option<u64>,
}

impl SurfaceOptions {
    /// The frame paths to try, in order, defaults filled in.
    pub fn profile_order(&self) -> Vec<ProfileChoice> {
        if self.profiles.is_empty() {
            vec![ProfileChoice::Gpu, ProfileChoice::File]
        } else {
            self.profiles.clone()
        }
    }
}

/// A frame path a command allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileChoice {
    /// The platform's shared GPU surfaces (IOSurface, DXGI, DMA-BUF).
    Gpu,
    /// The core: a shared file of frame slots.
    File,
}

/// What a hidden panel does to its live app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Hidden {
    /// Withhold frames, so the app idles (the default).
    #[default]
    Throttle,
    /// Withhold frames and tell the app it is hidden.
    Pause,
    /// End the run.
    Stop,
}

/// Whether a crashed live app starts again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Restart {
    /// Only when asked (the default).
    #[default]
    Manual,
    /// After a crash, with backoff, under the same approval.
    OnCrash,
}

impl Command {
    /// The hash of the whole declaration (serialized canonically, maps
    /// sorted): what "Always allow" is pinned to.
    pub fn template_hash(&self) -> ContentHash {
        ContentHash::of(&serde_json::to_vec(self).unwrap_or_default())
    }
}

/// A command param: sampled from a port's latest value when the command
/// runs, and refused unless it fits `pattern` or `enum`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Param {
    /// The port whose latest value it reads.
    pub from: PortRef,
    /// A JSON Pointer into that value; the whole value when absent. A
    /// string is used as is, a number or boolean as its JSON text; anything
    /// else is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pointer: Option<String>,
    /// A regular expression the whole value must match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    /// The values allowed.
    #[serde(rename = "enum", default, skip_serializing_if = "Option::is_none")]
    pub one_of: Option<Vec<String>>,
}

/// A port that runs a command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trigger {
    /// The port.
    pub from: PortRef,
    /// The least time between runs it starts ([`DEFAULT_MIN_INTERVAL_MS`]
    /// when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_interval_ms: Option<u64>,
    /// Wait this long after the last signal before running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debounce_ms: Option<u64>,
}

impl Trigger {
    /// The guard actually applied.
    pub fn min_interval(&self) -> u64 {
        self.min_interval_ms.unwrap_or(DEFAULT_MIN_INTERVAL_MS)
    }
}

/// What a trigger does while its command is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnBusy {
    /// Drop it (the default).
    #[default]
    Ignore,
    /// Cancel the running one and start again.
    Restart,
    /// Run once more after the current run ends (at most one queued).
    Queue,
}

/// The `{name}` placeholders in `template`, in order. `{{` and `}}` are
/// literal braces; anything else unbalanced is an error.
pub fn placeholders(template: &str) -> Result<Vec<&str>, String> {
    let mut names = Vec::new();
    scan(template, &mut |piece| {
        if let Piece::Name(name) = piece {
            names.push(name);
        }
    })?;
    Ok(names)
}

/// `template` with each placeholder replaced by `value(name)`; a name with
/// no value is an error.
pub fn interpolate(
    template: &str,
    value: &dyn Fn(&str) -> Option<String>,
) -> Result<String, String> {
    let mut out = String::new();
    let mut missing = None;
    scan(template, &mut |piece| match piece {
        Piece::Text(text) => out.push_str(text),
        Piece::Name(name) => match value(name) {
            Some(v) => out.push_str(&v),
            None => missing = missing.take().or(Some(name.to_owned())),
        },
    })?;
    match missing {
        Some(name) => Err(format!("{template:?} uses {{{name}}}, which has no value")),
        None => Ok(out),
    }
}

/// A piece of a template.
enum Piece<'a> {
    /// Literal text.
    Text(&'a str),
    /// A placeholder's name.
    Name(&'a str),
}

/// Split `template` into pieces, in order.
fn scan<'a>(template: &'a str, emit: &mut dyn FnMut(Piece<'a>)) -> Result<(), String> {
    let mut rest = template;
    while let Some(at) = rest.find(['{', '}']) {
        let (text, tail) = rest.split_at(at);
        emit(Piece::Text(text));
        if let Some(after) = tail.strip_prefix("{{") {
            emit(Piece::Text("{"));
            rest = after;
        } else if let Some(after) = tail.strip_prefix("}}") {
            emit(Piece::Text("}"));
            rest = after;
        } else if let Some(after) = tail.strip_prefix('{') {
            let (name, after) = after.split_once('}').ok_or_else(|| {
                format!("{template:?} has a \"{{\" with no \"}}\"; write {{{{ for a literal brace")
            })?;
            if !is_node_id(name) {
                return Err(format!(
                    "{template:?} has the placeholder {{{name}}}; a param name is 1-64 lowercase \
                     letters, digits, \"-\" and \"_\", starting with a letter"
                ));
            }
            emit(Piece::Name(name));
            rest = after;
        } else {
            return Err(format!(
                "{template:?} has a \"}}\" with no \"{{\"; write }}}} for a literal brace"
            ));
        }
    }
    emit(Piece::Text(rest));
    Ok(())
}

// ── Sinks ────────────────────────────────────────────────────────────────────

/// Where values go. Ports: [`crate::catalog::nodes::sink_accepts`] and
/// [`crate::catalog::nodes::sink_emits`], or a host sink's catalog's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(remote = "Self", tag = "kind", rename_all = "snake_case")]
pub enum Sink {
    /// Writes a project file (accepts `write`): schema-validated, with
    /// conflict detection; JSON is pretty-printed, and binary content
    /// (a PNG sprite sheet) is written byte for byte when it is the
    /// file's own type, at most [`crate::engine::MAX_WRITE`] bytes. Emits
    /// `written`, `conflict`, `error`.
    File {
        /// The file.
        path: ProjectPath,
        /// Its type; from the extension when absent. A schema parameter is
        /// validated on every write.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mime: Option<Mime>,
        /// Whether it may create the file when it doesn't exist.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        create: bool,
    },
    /// Stores a JSON value for the `state` source with the same key
    /// (accepts `set`).
    State {
        /// The key; the node id when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
        /// Local (default) or shared.
        #[serde(default)]
        storage: Storage,
        /// The project file the value belongs to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attach: Option<ProjectPath>,
    },
    /// Sends a message to the project's agent (accepts `send`): the one
    /// explicit escape hatch to chat.
    Agent {
        /// What the message is labelled with in chat.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        /// What the message asks of the agent.
        #[serde(default)]
        mode: AgentMode,
    },
    /// Shows a desktop notification (accepts `send`).
    Notify {
        /// The notification's title; the panel's when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    /// Opens what it is sent (accepts `open`; see [`crate::open`]), only
    /// in answer to the user: an element event, directly or through
    /// transforms.
    Open {},
    /// A sink the host adds ([`crate::catalog::HostKind`]), with the
    /// fields and ports the host's catalog declares for its kind.
    #[serde(skip)]
    Host(HostNode),
}

impl Serialize for Sink {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Host(node) => node.serialize(serializer),
            core => Self::serialize(core, serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Sink {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Raw::deserialize(deserializer).and_then(|raw| {
            let core = crate::catalog::shape::SINKS;
            tagged_node(raw.0, core, Self::deserialize, Self::Host)
                .map_err(serde::de::Error::custom)
        })
    }
}

/// What an `agent` sink's message asks of the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentMode {
    /// A message for chat: a question, a note, a request in words (the
    /// default).
    #[default]
    Ask,
    /// A change to make to the project, such as a mock's edits to apply to
    /// the real source: the payload describes it, typically JSON saying
    /// what should differ, and the agent makes the change in the project.
    Change,
}

impl AgentMode {
    /// The lowercase name the document uses.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Change => "change",
        }
    }
}

impl Sink {
    /// The state key a `state` sink writes, given its node id.
    pub fn state_key<'a>(&'a self, node: &'a str) -> Option<&'a str> {
        match self {
            Self::State { key, .. } => Some(key.as_deref().unwrap_or(node)),
            _ => None,
        }
    }
}

// ── Pipes ────────────────────────────────────────────────────────────────────

/// A connection from an emitted port to an accepted one, optionally
/// through transforms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pipe {
    /// The emitting end.
    pub from: PortRef,
    /// The accepting end.
    pub to: PortRef,
    /// Transforms in between, in order; each has one input and one output.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub via: Vec<String>,
    /// Gather a whole stream into one value (up to 16 MB).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub collect: bool,
    /// Wait this long after the last signal before passing it on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debounce_ms: Option<u64>,
    /// Into a command's `run`: the least time between runs it starts
    /// ([`DEFAULT_MIN_INTERVAL_MS`] when absent and `from` is not an
    /// element; a click is deliberate).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_interval_ms: Option<u64>,
}

#[cfg(test)]
mod tests;
