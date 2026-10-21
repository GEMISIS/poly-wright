//! The shape of every non-element part of a panel document, as data: the
//! checker walks a document against these tables (precise pointers,
//! unknown keys with did-you-mean), and the JSON Schema and the guide are
//! generated from the same tables, so the three never disagree.
//!
//! Elements are described by their [`super::ElementSpec`]s instead.

/// What a value must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ty {
    /// Any string.
    Str,
    /// A non-empty string.
    Text,
    /// `true` or `false`.
    Bool,
    /// A whole number in a range.
    UInt {
        /// The least allowed.
        min: u64,
        /// The most allowed.
        max: u64,
    },
    /// The document version, `1`.
    Version,
    /// A panel id: 1-64 lowercase letters, digits and `-`.
    PanelId,
    /// A node or port id.
    Id,
    /// A project path ([`crate::path::check`]).
    Path,
    /// A path inside the panel's folder, such as `transforms/x.js`.
    Asset,
    /// A project path or glob.
    Glob,
    /// A concrete media type.
    Mime,
    /// `node.port`.
    PortRef,
    /// A JSON Pointer (`""` or starting with `/`).
    Pointer,
    /// A regular expression.
    Pattern,
    /// A JSON Schema in the supported subset ([`crate::schema`]).
    Schema,
    /// Any JSON.
    Json,
    /// One of these strings.
    Enum(&'static [&'static str]),
    /// One of the first strings, or one of the second: old names still
    /// read, so older documents keep working, but never taught (the schema
    /// and the guide show only the first).
    Renamed(&'static [&'static str], &'static [&'static str]),
    /// An array of this.
    List(&'static Ty),
    /// An object whose keys follow `key` and whose values are this.
    Map(Key, &'static Ty),
    /// An object with these fields.
    Shape(&'static [Field]),
    /// An object whose `kind` picks one of these field lists.
    Tagged(&'static [Variant]),
    /// A source: an object whose `kind` is one of [`SOURCES`] or a source
    /// the host adds ([`super::Catalog::source_variants`]).
    Source,
    /// A sink: one of [`SINKS`] or a sink the host adds, likewise.
    Sink,
    /// A port declaration: a media type, or `{mime, mode, optional}`.
    PortDecl,
    /// A test literal: `{"json": ...}`, `{"text": "..."}` or
    /// `{"lines": [...]}`.
    TestValue,
    /// The element tree's root (checked against the catalog).
    Element,
}

/// What an object's keys must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Node ids ([`crate::path::is_node_id`]).
    Id,
    /// Environment variable names: letters, digits and `_`, not starting
    /// with a digit.
    Env,
}

/// One field of an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    /// Its key.
    pub name: &'static str,
    /// What it takes.
    pub ty: Ty,
    /// Whether it must be present.
    pub required: bool,
    /// What it is for, one sentence.
    pub doc: &'static str,
}

/// One `kind` of a tagged object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Variant {
    /// The `kind` value.
    pub kind: &'static str,
    /// What it is, one sentence.
    pub doc: &'static str,
    /// Its fields besides `kind`.
    pub fields: &'static [Field],
}

/// An optional field.
pub const fn opt(name: &'static str, ty: Ty, doc: &'static str) -> Field {
    Field {
        name,
        ty,
        required: false,
        doc,
    }
}

/// A required field.
pub const fn req(name: &'static str, ty: Ty, doc: &'static str) -> Field {
    Field {
        name,
        ty,
        required: true,
        doc,
    }
}

/// The most milliseconds a debounce or interval may be: an hour.
pub const MAX_MS: u64 = 3_600_000;

const MS: Ty = Ty::UInt {
    min: 0,
    max: MAX_MS,
};

// ── Top level ────────────────────────────────────────────────────────────────

/// The document's own fields.
pub const DOCUMENT: &[Field] = &[
    req(
        "pipeui",
        Ty::Version,
        "Always 1: marks the file as a pipeui panel.",
    ),
    req(
        "id",
        Ty::PanelId,
        "The panel id; the file is .polywright/panels/<id>.json.",
    ),
    req("title", Ty::Text, "The panel's title."),
    opt("description", Ty::Str, "What the panel is for."),
    opt(
        "edits",
        Ty::List(&Ty::Text),
        "The kinds of the app's records the panel edits, by name, so agents know what it is for.",
    ),
    opt(
        "schemas",
        Ty::Map(Key::Id, &Ty::Schema),
        "Named JSON Schemas, used as application/json; schema=<name> and by forms.",
    ),
    req("ui", Ty::Element, "The element tree."),
    opt(
        "sources",
        Ty::Map(Key::Id, &Ty::Source),
        "Where values come from, by node id.",
    ),
    opt(
        "transforms",
        Ty::Map(Key::Id, &Ty::Tagged(TRANSFORMS)),
        "What reshapes values, by node id.",
    ),
    opt(
        "commands",
        Ty::Map(Key::Id, &Ty::Shape(COMMAND)),
        "Processes buttons and other ports run, by node id.",
    ),
    opt(
        "sinks",
        Ty::Map(Key::Id, &Ty::Sink),
        "Where values go, by node id.",
    ),
    opt(
        "pipes",
        Ty::List(&Ty::Shape(PIPE)),
        "The connections from emitted ports to accepted ports.",
    ),
];

// ── Sources ──────────────────────────────────────────────────────────────────

const ATTACH: Field = opt(
    "attach",
    Ty::Path,
    "The project file the value belongs to: it follows renames and is kept (orphaned) on delete.",
);
const STORAGE: Field = opt(
    "storage",
    Ty::Enum(&["local", "shared"]),
    "local (default, this machine only) or shared (in the project).",
);
const STATE_KEY: Field = opt(
    "key",
    Ty::Id,
    "The state key; the node id when absent. A state sink with the same key writes it.",
);

/// Every source kind.
pub const SOURCES: &[Variant] = &[
    Variant {
        kind: "file",
        doc: "One project file, re-read when it changes. Emits value, exists, changed.",
        fields: &[
            req("path", Ty::Path, "The file."),
            opt(
                "mime",
                Ty::Mime,
                "Its type; from the extension when absent. May name a schema.",
            ),
            opt(
                "default",
                Ty::Json,
                "What value carries while the file doesn't exist.",
            ),
        ],
    },
    Variant {
        kind: "files",
        doc: "A listing of project files matching globs. Emits value (files+json), changed.",
        fields: &[req("globs", Ty::List(&Ty::Glob), "Paths or globs.")],
    },
    Variant {
        kind: "state",
        doc: "A persisted JSON value, written by a state sink with the same key. Emits value.",
        fields: &[
            STATE_KEY,
            STORAGE,
            ATTACH,
            opt("initial", Ty::Json, "The value before anything is stored."),
            opt("schema", Ty::Id, "A schema in schemas the value follows."),
        ],
    },
    Variant {
        kind: "timer",
        doc: "A periodic tick. Emits tick.",
        fields: &[
            req(
                "every_ms",
                Ty::UInt {
                    min: 100,
                    max: 86_400_000,
                },
                "The period, at least 100 ms.",
            ),
            opt(
                "immediate",
                Ty::Bool,
                "Also tick once when the panel opens.",
            ),
        ],
    },
    Variant {
        kind: "panel",
        doc: "The panel itself. Emits open (when its engine starts) and visible.",
        fields: &[],
    },
];

// ── Transforms ───────────────────────────────────────────────────────────────

const PORTS_IN: Field = req(
    "in",
    Ty::Map(Key::Id, &Ty::PortDecl),
    "Input ports: a media type, or {\"mime\", \"mode\", \"optional\"}.",
);
const PORTS_OUT: Field = req(
    "out",
    Ty::Map(Key::Id, &Ty::PortDecl),
    "Output ports, by name, each a media type.",
);
const BUILTIN_IN: Field = opt(
    "in",
    Ty::Map(Key::Id, &Ty::PortDecl),
    "Input ports; the builtin's own when absent.",
);
const BUILTIN_OUT: Field = opt(
    "out",
    Ty::Map(Key::Id, &Ty::PortDecl),
    "Output ports; the builtin's own when absent.",
);
const FIRE: Field = opt(
    "fire",
    Ty::List(&Ty::Id),
    "The inputs whose new values run it; others are sampled. Every input when absent.",
);
const MODE: Field = opt(
    "mode",
    Ty::Enum(&["value", "lines"]),
    "value (default): once per firing with every input; lines: batches of lines from one stream input.",
);
const LIMITS: Field = opt(
    "limits",
    Ty::Shape(&[
        opt(
            "fuel",
            Ty::UInt {
                min: 1,
                max: 10_000_000_000,
            },
            "Instructions per call (default 1e9).",
        ),
        opt(
            "time_ms",
            Ty::UInt {
                min: 1,
                max: 30_000,
            },
            "Wall time per call (default 2000).",
        ),
        opt(
            "memory_mb",
            Ty::UInt { min: 1, max: 512 },
            "Memory (default 64).",
        ),
        opt(
            "output_mb",
            Ty::UInt { min: 1, max: 64 },
            "Output per call (default 16).",
        ),
    ]),
    "Raised resource limits, up to hard caps.",
);
const TESTS: Field = opt(
    "tests",
    Ty::List(&Ty::Shape(&[
        opt("name", Ty::Str, "What it checks."),
        req(
            "inputs",
            Ty::Map(Key::Id, &Ty::TestValue),
            "A literal per input port.",
        ),
        req(
            "expect",
            Ty::Map(Key::Id, &Ty::TestValue),
            "The outputs expected; ports not listed aren't checked.",
        ),
    ])),
    "Inline tests, run when the panel is checked.",
);
const CONFIG: Field = opt(
    "config",
    Ty::Json,
    "Passed to the transform's init; a builtin's settings.",
);

/// Every transform kind.
pub const TRANSFORMS: &[Variant] = &[
    Variant {
        kind: "js",
        doc: "JavaScript in the bundled sandboxed engine: export function run(inputs), or onLines(lines, emit, state) in lines mode.",
        fields: &[
            req(
                "src",
                Ty::Asset,
                "The script in the panel folder, such as transforms/summarize.js.",
            ),
            PORTS_IN,
            PORTS_OUT,
            FIRE,
            MODE,
            LIMITS,
            TESTS,
            CONFIG,
        ],
    },
    Variant {
        kind: "wasm",
        doc: "A precompiled pipeui:transform@0.1.0 WebAssembly component.",
        fields: &[
            req(
                "src",
                Ty::Asset,
                "The component in the panel folder, such as transforms/parse.wasm.",
            ),
            PORTS_IN,
            PORTS_OUT,
            FIRE,
            MODE,
            LIMITS,
            TESTS,
            CONFIG,
        ],
    },
    Variant {
        kind: "builtin",
        doc: "One of the core's builtin transforms (see Builtin transforms).",
        fields: &[
            req("name", Ty::Text, "The builtin's name."),
            BUILTIN_IN,
            BUILTIN_OUT,
            FIRE,
            MODE,
            TESTS,
            CONFIG,
        ],
    },
];

// ── Commands ─────────────────────────────────────────────────────────────────

/// A command's fields.
pub const COMMAND: &[Field] = &[
    opt(
        "title",
        Ty::Text,
        "What the approval strip calls it; its id when absent.",
    ),
    req(
        "argv",
        Ty::List(&Ty::Str),
        "The program and its arguments. argv[0] is a literal; never a shell.",
    ),
    opt(
        "cwd",
        Ty::Path,
        "The working directory; the project root when absent.",
    ),
    opt(
        "env",
        Ty::Map(Key::Env, &Ty::Str),
        "Variables added to the inherited environment; values may hold {param}.",
    ),
    opt(
        "params",
        Ty::Map(Key::Id, &Ty::Shape(PARAM)),
        "Values sampled at run time for the {param} placeholders.",
    ),
    req(
        "category",
        Ty::Renamed(
            &[
                "check",
                "make",
                "edit",
                "run",
                "external",
                "spending",
                "destructive",
            ],
            &["testing", "build", "code", "lint"],
        ),
        "What it does: check, make, edit or run locally follow the autonomy; external, spending and destructive always ask first.",
    ),
    opt(
        "timeout_s",
        Ty::UInt {
            min: 1,
            max: 86_400,
        },
        "Kill it after this many seconds.",
    ),
    opt(
        "on_busy",
        Ty::Enum(&["ignore", "restart", "queue"]),
        "What a run signal does while it runs: ignore (default), restart, or queue one more.",
    ),
    opt(
        "triggers",
        Ty::List(&Ty::Shape(TRIGGER)),
        "Ports that run it besides pipes into run, such as a files source's changed.",
    ),
    opt(
        "surface",
        Ty::Shape(SURFACE),
        "The app renders live into a live_view: adds the surface, title and cursor ports it emits and the input and size it accepts.",
    ),
    opt(
        "ports",
        Ty::Shape(PORTS),
        "The app's own data ports, only with surface: what the panel sends it and what it emits.",
    ),
];

/// A command's `surface` fields.
pub const SURFACE: &[Field] = &[
    opt(
        "profiles",
        Ty::List(&Ty::Enum(&["gpu", "file"])),
        "Frame paths to try, in order: gpu (shared GPU surfaces), file (a shared file); both when absent.",
    ),
    opt(
        "max_fps",
        Ty::UInt { min: 1, max: 240 },
        "The most frames a second shown; the display's rate when absent.",
    ),
    opt(
        "hidden",
        Ty::Enum(&["throttle", "pause", "stop"]),
        "While the panel is hidden: throttle (default) withholds frames, pause also tells the app, stop ends the run.",
    ),
    opt(
        "restart",
        Ty::Enum(&["manual", "on_crash"]),
        "manual (default), or on_crash: start again after a crash, with backoff, under the same approval.",
    ),
    opt(
        "connect_timeout_s",
        Ty::UInt { min: 1, max: 600 },
        "How long the app has to connect after it starts (default 20).",
    ),
];

/// Declared ports: a webview's and a live-view command's `ports`.
pub const PORTS: &[Field] = &[
    opt(
        "in",
        Ty::Map(Key::Id, &Ty::PortDecl),
        "What it accepts, by name: a media type, or {\"mime\", \"mode\"}.",
    ),
    opt(
        "out",
        Ty::Map(Key::Id, &Ty::PortDecl),
        "What it emits, by name, likewise.",
    ),
];

/// A command param's fields.
pub const PARAM: &[Field] = &[
    req("from", Ty::PortRef, "The port whose latest value it reads."),
    opt(
        "pointer",
        Ty::Pointer,
        "A JSON Pointer into that value; the whole value when absent.",
    ),
    opt(
        "pattern",
        Ty::Pattern,
        "A regular expression the whole value must match.",
    ),
    opt("enum", Ty::List(&Ty::Str), "The values allowed."),
];

/// A trigger's fields.
pub const TRIGGER: &[Field] = &[
    req(
        "from",
        Ty::PortRef,
        "The port whose signals run the command.",
    ),
    opt(
        "min_interval_ms",
        MS,
        "The least time between runs it starts (default 1000): the feedback-loop guard.",
    ),
    opt(
        "debounce_ms",
        MS,
        "Wait this long after the last signal before running.",
    ),
];

// ── Sinks ────────────────────────────────────────────────────────────────────

/// Every sink kind.
pub const SINKS: &[Variant] = &[
    Variant {
        kind: "file",
        doc: "Writes a project file (accepts write): validated, conflict-checked, JSON pretty-printed. Emits written, conflict, error.",
        fields: &[
            req("path", Ty::Path, "The file."),
            opt(
                "mime",
                Ty::Mime,
                "Its type; from the extension when absent. A schema is validated on every write.",
            ),
            opt(
                "create",
                Ty::Bool,
                "Whether it may create the file when it doesn't exist.",
            ),
        ],
    },
    Variant {
        kind: "state",
        doc: "Stores a JSON value (accepts set) for the state source with the same key.",
        fields: &[STATE_KEY, STORAGE, ATTACH],
    },
    Variant {
        kind: "agent",
        doc: "Sends a message to the project's agent (accepts send): the one explicit escape hatch to chat.",
        fields: &[
            opt(
                "label",
                Ty::Text,
                "What the message is labelled with in chat.",
            ),
            opt(
                "mode",
                Ty::Enum(&["ask", "change"]),
                "ask (default): a message for chat; change: a change to make to the project, such as a mock's edits as JSON saying what should differ.",
            ),
        ],
    },
    Variant {
        kind: "notify",
        doc: "Shows a desktop notification (accepts send).",
        fields: &[opt(
            "title",
            Ty::Text,
            "The notification's title; the panel's when absent.",
        )],
    },
    Variant {
        kind: "open",
        doc: "Opens a file or another part of the app (accepts open) when the user asks for it; see Open targets.",
        fields: &[],
    },
];

// ── Pipes ────────────────────────────────────────────────────────────────────

/// A pipe's fields.
pub const PIPE: &[Field] = &[
    req("from", Ty::PortRef, "The emitting end: node.port."),
    req("to", Ty::PortRef, "The accepting end: node.port."),
    opt(
        "via",
        Ty::List(&Ty::Id),
        "Transforms in between, in order; each has one input and one output.",
    ),
    opt(
        "collect",
        Ty::Bool,
        "Gather a whole stream into one value (up to 16 MB).",
    ),
    opt(
        "debounce_ms",
        MS,
        "Wait this long after the last signal before passing it on.",
    ),
    opt(
        "min_interval_ms",
        MS,
        "Into a command's run: the least time between runs it starts.",
    ),
];

/// The long form of a port declaration.
pub const PORT_DECL: &[Field] = &[
    req(
        "mime",
        Ty::Mime,
        "What it carries; schema=<name> names a schema.",
    ),
    opt(
        "mode",
        Ty::Enum(&["value", "stream", "event"]),
        "value (default), stream or event.",
    ),
    opt(
        "optional",
        Ty::Bool,
        "For an input: the transform may run before it has a value.",
    ),
];

/// A webview's `serve` prop.
pub const SERVE: &[Field] = &[
    req(
        "dir",
        Ty::Path,
        "The project folder to serve, such as site.",
    ),
    opt(
        "page",
        Ty::Text,
        "The page to open in it (default index.html).",
    ),
    opt(
        "live",
        Ty::Bool,
        "Reload when files in it change; CSS-only changes re-link without a flash.",
    ),
];

/// A graph's `edit` prop.
pub const GRAPH_EDIT: &[Field] = &[
    opt("move", Ty::Bool, "Drag nodes (emits moved)."),
    opt(
        "connect",
        Ty::Bool,
        "Draw an edge between nodes (emits connect).",
    ),
    opt("create", Ty::Bool, "Add a node (emits create)."),
    opt("delete", Ty::Bool, "Delete nodes and edges (emits delete)."),
    opt("rename", Ty::Bool, "Rename a node (emits rename)."),
];

/// A webview's `capabilities` prop.
pub const CAPABILITIES: &[Field] = &[
    opt(
        "network",
        Ty::List(&Ty::Text),
        "Origins the page may fetch from, such as https://api.example.com (the user is asked).",
    ),
    opt(
        "files",
        Ty::List(&Ty::Glob),
        "Project files the page may load.",
    ),
];
