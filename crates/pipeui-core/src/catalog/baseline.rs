//! The baseline elements: minimal, one job each. This list is the contract
//! renderers draw; change a port or prop here and every renderer, the
//! schema and the guide follow.

use super::{Children, ElementSpec, PortSpec, PropSpec, PropType, Surface};
use crate::payload::PortMode::{self, Event, Stream, Value};
use crate::wellknown::{
    ERROR, EVENT, FILE_REF, FILES, GRAPH, OPEN, PROGRESS, RUN, SERIES, STATUS, SUBJECT, SURFACE,
    SURFACE_INPUT, SURFACE_SIZE, SURFACE_STATE, TABLE, TREE,
};

/// A port.
pub(super) const fn port(
    name: &'static str,
    mimes: &'static [&'static str],
    mode: PortMode,
    doc: &'static str,
) -> PortSpec {
    PortSpec {
        name,
        mimes,
        mode,
        doc,
        user_only: false,
    }
}

/// An optional prop.
pub(super) const fn prop(name: &'static str, ty: PropType, doc: &'static str) -> PropSpec {
    PropSpec {
        name,
        ty,
        required: false,
        doc,
    }
}

/// A required prop.
pub(super) const fn required(name: &'static str, ty: PropType, doc: &'static str) -> PropSpec {
    PropSpec {
        name,
        ty,
        required: true,
        doc,
    }
}

// ── Shared pieces ────────────────────────────────────────────────────────────

const ANY: &[&str] = &["*/*"];
const JSON: &[&str] = &["application/json"];
const PLAIN: &[&str] = &["text/plain"];
const EVENTS: &[&str] = &[EVENT];

pub(super) const CLICK: PortSpec = port(
    "click",
    EVENTS,
    Event,
    "The user clicked it: an event with modifiers and, where meaningful, what was hit.",
);
const CLICK_ONLY: &[PortSpec] = &[CLICK];

/// An editor's `subject`: the record it edits.
pub(super) const SUBJECT_PORT: PortSpec = port(
    "subject",
    &[SUBJECT, "application/json"],
    Value,
    "The record it edits, by key: a selection builtin's subject ({\"key\", \"item\"}). Its edits, undo and drafts are kept per key, so each record shows its own; with no record open it offers nothing to edit. Its save names the record in its type (a subject parameter), so a sink refuses one for another. Bind every editor of a project's items to one.",
);

const GAP: PropSpec = prop(
    "gap",
    PropType::Integer { min: 0, max: 64 },
    "Space between children, in points.",
);
const ALIGN: PropSpec = prop(
    "align",
    PropType::Enum(&["start", "center", "end", "stretch"]),
    "Children across the cross axis (a column's width, a row's height); default start.",
);
const HEIGHT: PropSpec = prop(
    "height",
    PropType::Integer { min: 40, max: 2000 },
    "Height in points.",
);
const WEB_HEIGHT: PropSpec = prop(
    "height",
    PropType::Integer {
        min: 120,
        max: 2000,
    },
    "Height in points.",
);
const FILL: PropSpec = prop(
    "fill",
    PropType::Bool,
    "Take the rest of the panel's height.",
);
const TEXT: PropSpec = prop(
    "text",
    PropType::String,
    "Literal content, shown until value delivers some.",
);
const LABEL: PropSpec = required("label", PropType::String, "Its name, shown and read aloud.");
const SRC: PropSpec = prop(
    "src",
    PropType::Path,
    "A project path or a panel-folder asset, shown until src delivers one.",
);
const AUTOPLAY: PropSpec = prop("autoplay", PropType::Bool, "Start playing once loaded.");

const PLAY: PortSpec = port("play", ANY, Event, "Start playing.");
const PAUSE: PortSpec = port("pause", ANY, Event, "Pause.");
const SEEK: PortSpec = port("seek", JSON, Event, "Jump to this many seconds.");
const MUTED: PortSpec = port(
    "muted",
    JSON,
    Value,
    "Whether the sound is off (true/false).",
);
const TIME: PortSpec = port("time", JSON, Value, "The playhead, in seconds.");
const PLAY_STATE: PortSpec = port(
    "state",
    JSON,
    Value,
    "\"loading\", \"playing\", \"paused\", \"ended\" or \"error\".",
);
const DURATION: PortSpec = port("duration", JSON, Value, "The length, in seconds.");

/// Every audio type the audio element plays: mp3, wav, flac, ogg, aac, m4a,
/// webm.
pub(crate) const AUDIO_MIMES: &[&str] = &[
    "audio/mpeg",
    "audio/wav",
    "audio/x-wav",
    "audio/flac",
    "audio/ogg",
    "audio/aac",
    "audio/mp4",
    "audio/webm",
    FILE_REF,
];

/// The picture types image (and markdown's images) show.
pub(crate) const IMAGE_MIMES: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    FILE_REF,
];

/// A layout container that takes any number of children.
pub(super) const fn layout(
    kind: &'static str,
    summary: &'static str,
    props: &'static [PropSpec],
    example: &'static str,
) -> ElementSpec {
    ElementSpec {
        kind,
        summary,
        accepts: &[],
        emits: CLICK_ONLY,
        props,
        surface: Surface::Native,
        children: Children::Any,
        example,
    }
}

// ── The list ─────────────────────────────────────────────────────────────────

/// Every baseline element, in guide order.
pub(crate) const SPECS: &[ElementSpec] = &[
    layout(
        "column",
        "Stacks its children top to bottom.",
        &[GAP, ALIGN],
        r#"{"kind": "column", "gap": 8, "children": [{"kind": "text", "text": "Hello"}]}"#,
    ),
    layout(
        "row",
        "Lays its children out left to right.",
        &[
            GAP,
            ALIGN,
            prop(
                "wrap",
                PropType::Bool,
                "Wrap onto more lines when narrow (default true); false keeps one line, which scrolls sideways inside the row.",
            ),
        ],
        r#"{"kind": "row", "children": [{"kind": "button", "id": "run", "label": "Run"}]}"#,
    ),
    layout(
        "grid",
        "Lays its children out in equal columns, row by row.",
        &[
            required(
                "columns",
                PropType::Integer { min: 1, max: 12 },
                "How many columns.",
            ),
            GAP,
        ],
        r#"{"kind": "grid", "columns": 3, "children": []}"#,
    ),
    layout(
        "card",
        "Groups its children in a framed box with an optional title.",
        &[
            prop("title", PropType::String, "The heading."),
            prop("collapsible", PropType::Bool, "Let the user fold it."),
            prop("collapsed", PropType::Bool, "Start folded."),
        ],
        r#"{"kind": "card", "title": "Status", "children": []}"#,
    ),
    ElementSpec {
        kind: "split",
        summary: "Two panes side by side or stacked, with a draggable divider.",
        accepts: &[],
        emits: CLICK_ONLY,
        props: &[
            prop(
                "direction",
                PropType::Enum(&["horizontal", "vertical"]),
                "horizontal (default) puts the panes side by side.",
            ),
            prop(
                "ratio",
                PropType::Number,
                "The first pane's share, 0.1 to 0.9.",
            ),
        ],
        surface: Surface::Native,
        children: Children::Exactly(2),
        example: r#"{"kind": "split", "children": [{"kind": "table", "id": "list"}, {"kind": "markdown", "id": "detail"}]}"#,
    },
    layout(
        "scroll",
        "Scrolls its children when they are taller than the space; never holds a web surface.",
        &[prop(
            "max_height",
            PropType::Integer { min: 40, max: 4000 },
            "The most it grows to before scrolling, in points.",
        )],
        r#"{"kind": "scroll", "max_height": 300, "children": []}"#,
    ),
    ElementSpec {
        kind: "tabs",
        summary: "Shows one child at a time, chosen by a row of tabs.",
        accepts: &[port(
            "selected",
            JSON,
            Value,
            "Select a tab by index or label.",
        )],
        emits: &[
            port(
                "selected",
                JSON,
                Value,
                "The selected tab: {\"index\": 0, \"label\": \"Overview\"}.",
            ),
            CLICK,
        ],
        props: &[required(
            "labels",
            PropType::Strings,
            "One label per child, in order.",
        )],
        surface: Surface::Native,
        children: Children::Any,
        example: r#"{"kind": "tabs", "labels": ["Summary", "Log"], "children": [{"kind": "badge", "id": "status"}, {"kind": "log", "id": "log"}]}"#,
    },
    ElementSpec {
        kind: "divider",
        summary: "A thin line between sections.",
        accepts: &[],
        emits: CLICK_ONLY,
        props: &[],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "divider"}"#,
    },
    ElementSpec {
        kind: "text",
        summary: "A line or paragraph of plain text.",
        accepts: &[port(
            "value",
            &["text/plain", "application/json"],
            Value,
            "The text; a JSON scalar shows as its text.",
        )],
        emits: CLICK_ONLY,
        props: &[
            TEXT,
            prop(
                "style",
                PropType::Enum(&["body", "title", "heading", "caption", "mono"]),
                "How it looks.",
            ),
            prop("wrap", PropType::Bool, "Wrap long lines (default true)."),
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "text", "text": "Last run", "style": "caption"}"#,
    },
    ElementSpec {
        kind: "markdown",
        summary: "Rendered Markdown; images via ![alt](path) from the panel folder or declared project files (png, jpeg, gif, webp, svg).",
        accepts: &[port(
            "value",
            &["text/markdown", "text/plain"],
            Value,
            "The Markdown source.",
        )],
        emits: &[
            port(
                "link",
                EVENTS,
                Event,
                "A link was clicked; href is its target.",
            ),
            CLICK,
        ],
        props: &[
            TEXT,
            prop(
                "files",
                PropType::Globs,
                "Project files its images may show, besides the panel folder's own.",
            ),
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r##"{"kind": "markdown", "text": "# Notes\n![diagram](assets/flow.png)"}"##,
    },
    ElementSpec {
        kind: "code",
        summary: "Source code or JSON in a monospace block, highlighted by language.",
        accepts: &[port(
            "value",
            &["text/*", "application/json"],
            Value,
            "The code; JSON is pretty-printed.",
        )],
        emits: CLICK_ONLY,
        props: &[
            TEXT,
            prop(
                "language",
                PropType::String,
                "The language to highlight, such as rust or json.",
            ),
            prop("line_numbers", PropType::Bool, "Show line numbers."),
            prop("wrap", PropType::Bool, "Wrap long lines."),
            HEIGHT,
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "code", "id": "config", "language": "json"}"#,
    },
    ElementSpec {
        kind: "image",
        summary: "A picture.",
        accepts: &[port(
            "src",
            IMAGE_MIMES,
            Value,
            "The picture, or a reference to its file.",
        )],
        emits: &[port(
            "click",
            EVENTS,
            Event,
            "The user clicked it; hit is {\"x\": 0.5, \"y\": 0.2} as fractions of its size.",
        )],
        props: &[
            SRC,
            prop(
                "alt",
                PropType::String,
                "What it shows, for screen readers.",
            ),
            prop(
                "fit",
                PropType::Enum(&["contain", "cover", "fill"]),
                "How it fills its box.",
            ),
            HEIGHT,
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "image", "src": "docs/architecture.png", "alt": "Architecture"}"#,
    },
    ElementSpec {
        kind: "video",
        summary: "A video surface with no controls of its own; drive it from buttons through its ports.",
        accepts: &[
            port(
                "src",
                &["video/*", FILE_REF],
                Value,
                "The video, or a reference to its file.",
            ),
            PLAY,
            PAUSE,
            SEEK,
            port("rate", JSON, Value, "Playback speed, 1 is normal."),
            MUTED,
        ],
        emits: &[TIME, PLAY_STATE, DURATION, CLICK],
        props: &[
            SRC,
            WEB_HEIGHT,
            FILL,
            prop(
                "fit",
                PropType::Enum(&["contain", "cover"]),
                "How it fills its box.",
            ),
            prop("loop", PropType::Bool, "Start again at the end."),
            AUTOPLAY,
            prop("muted", PropType::Bool, "Start muted."),
        ],
        surface: Surface::Web("video"),
        children: Children::None,
        example: r#"{"kind": "video", "id": "demo", "src": "media/demo.mp4", "height": 360}"#,
    },
    ElementSpec {
        kind: "audio",
        summary: "An audio player (mp3, wav, flac, ogg, aac, m4a, webm) with an optional level meter; drive it through its ports.",
        accepts: &[
            port(
                "src",
                AUDIO_MIMES,
                Value,
                "The audio, or a reference to its file.",
            ),
            PLAY,
            PAUSE,
            SEEK,
            port("volume", JSON, Value, "Volume from 0 to 1."),
            MUTED,
            port(
                "loop",
                JSON,
                Value,
                "Whether to start again at the end (true/false).",
            ),
        ],
        emits: &[
            TIME,
            PLAY_STATE,
            DURATION,
            port(
                "level",
                JSON,
                Value,
                "The output level from 0 to 1, when meter is on.",
            ),
            CLICK,
        ],
        props: &[
            SRC,
            prop(
                "meter",
                PropType::Bool,
                "Show a level meter and emit level.",
            ),
            WEB_HEIGHT,
            FILL,
            AUTOPLAY,
        ],
        surface: Surface::Web("audio"),
        children: Children::None,
        example: r#"{"kind": "audio", "id": "take", "src": "audio/take-3.flac", "meter": true, "height": 120}"#,
    },
    ElementSpec {
        kind: "model3d",
        summary: "A 3D model viewer (glb, gltf, obj, stl).",
        accepts: &[
            port(
                "src",
                &[
                    "model/gltf-binary",
                    "model/gltf+json",
                    "model/obj",
                    "model/stl",
                    FILE_REF,
                ],
                Value,
                "The model, or a reference to its file.",
            ),
            port("select", JSON, Value, "Highlight the part with this name."),
        ],
        emits: &[
            port(
                "select",
                EVENTS,
                Event,
                "A part was picked; hit is {\"name\": \"arm\"}.",
            ),
            CLICK,
        ],
        props: &[
            SRC,
            WEB_HEIGHT,
            FILL,
            prop(
                "toolbar",
                PropType::Bool,
                "Show the view toolbar (default true).",
            ),
            prop(
                "details",
                PropType::Json,
                "Per-part notes: {\"arm\": {\"text\": \"...\"}}.",
            ),
        ],
        surface: Surface::Web("model3d"),
        children: Children::None,
        example: r#"{"kind": "model3d", "src": "models/robot.glb", "height": 420}"#,
    },
    ElementSpec {
        kind: "table",
        summary: "Rows and columns.",
        accepts: &[port(
            "value",
            &[TABLE, "application/json", "text/csv"],
            Value,
            "A table, a JSON array of objects, or CSV. A row's $key keys it (never a column): a pick sends the key, never its place; $selected marks the open row.",
        )],
        emits: &[
            port(
                "select",
                EVENTS,
                Event,
                "A row was picked; hit is {\"key\": \"kind/id\"} for a keyed row (one with $key, as a selection builtin's rows are), else {\"row\": 3}.",
            ),
            CLICK,
        ],
        props: &[
            prop(
                "columns",
                PropType::Json,
                "Columns as in vnd.pipeui.table+json, overriding the data's.",
            ),
            prop("sortable", PropType::Bool, "Let the user sort by a column."),
            prop(
                "empty",
                PropType::String,
                "What to show when there are no rows.",
            ),
            HEIGHT,
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "table", "id": "failures", "empty": "No failures"}"#,
    },
    ElementSpec {
        kind: "chart",
        summary: "A line, bar or area chart of named series.",
        accepts: &[port("value", &[SERIES], Value, "The series.")],
        emits: &[
            port(
                "select",
                EVENTS,
                Event,
                "A point was picked; hit is {\"series\": 0, \"index\": 5}.",
            ),
            CLICK,
        ],
        props: &[
            prop(
                "type",
                PropType::Enum(&["line", "bar", "area"]),
                "The chart type (default line).",
            ),
            prop("stacked", PropType::Bool, "Stack bars or areas."),
            prop("title", PropType::String, "A heading."),
            HEIGHT,
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "chart", "id": "trend", "type": "line", "height": 180}"#,
    },
    ElementSpec {
        kind: "graph",
        summary: "Nodes and edges, laid out and drawn: an architecture, a flow, a dependency map; editable where the panel allows it.",
        accepts: &[
            port(
                "value",
                &[GRAPH, "text/vnd.mermaid", "text/plain"],
                Value,
                "The graph, or Mermaid flowchart source (text/plain is read as Mermaid).",
            ),
            port(
                "select",
                JSON,
                Value,
                "Select these: {\"nodes\": [ids], \"edges\": [ids]}.",
            ),
            port(
                "focus",
                &["text/plain", "application/json"],
                Event,
                "Scroll to this node id and centre it.",
            ),
        ],
        emits: &[
            port(
                "select",
                JSON,
                Value,
                "The selection changed: {\"nodes\": [ids], \"edges\": [ids]}.",
            ),
            port(
                "click",
                EVENTS,
                Event,
                "Any click, the same node again too; hit is the node or edge id, value is {\"on\": \"node\"} (or edge, background).",
            ),
            port(
                "action",
                JSON,
                Event,
                "An item of a node's actions menu: {\"node\": id, \"action\": id}.",
            ),
            port(
                "open",
                &[OPEN],
                Event,
                "A node's open, from its Open menu item; pipe it to an open sink.",
            ),
            port(
                "moved",
                JSON,
                Event,
                "A node was dragged: {\"node\": id, \"x\": 10, \"y\": 20}.",
            ),
            port(
                "connect",
                JSON,
                Event,
                "An edge was drawn: {\"from\": id, \"to\": id}.",
            ),
            port(
                "create",
                JSON,
                Event,
                "A node was asked for: {\"x\": 10, \"y\": 20}, with \"from\" when dragged out of a node.",
            ),
            port(
                "delete",
                JSON,
                Event,
                "Deletion was asked for: {\"nodes\": [ids], \"edges\": [ids]}.",
            ),
            port(
                "rename",
                JSON,
                Event,
                "A node was renamed: {\"node\": id, \"label\": \"New name\"}.",
            ),
        ],
        props: &[
            prop(
                "source",
                PropType::String,
                "Mermaid flowchart source, shown until value delivers a graph.",
            ),
            prop(
                "edit",
                PropType::Json,
                "Which edits it offers: {\"move\", \"connect\", \"create\", \"delete\", \"rename\"}, each true or false (all false by default); one shows only when its port is piped somewhere. Edits are events: the graph changes when new data arrives on value.",
            ),
            prop(
                "fit",
                PropType::Bool,
                "Zoom to show the whole graph when new data arrives.",
            ),
            HEIGHT,
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "graph", "id": "arch", "source": "flowchart LR\n  ui --> core", "edit": {"move": true}, "height": 320}"#,
    },
    ElementSpec {
        kind: "tree",
        summary: "Collapsible rows of folders and items: a file explorer, an outline, a table of contents, any hierarchy. Use it, not a webview, for these.",
        accepts: &[
            port(
                "value",
                &[TREE, FILES],
                Value,
                "The items, or a files source's list (its folders come from the paths: folders first, then by name).",
            ),
            port(
                "select",
                &["text/plain", "application/json"],
                Value,
                "Select the item with this id (a path, for files) and show it, opening its folders.",
            ),
        ],
        emits: &[
            port(
                "select",
                EVENTS,
                Event,
                "An item was picked (a click, or the arrow keys); hit is its id, value is {\"id\", \"label\", \"folder\"}.",
            ),
            port(
                "open",
                &[OPEN],
                Event,
                "Double-click or Enter on an item that opens: a file, or an item with an open; pipe it to an open sink.",
            ),
            port(
                "toggle",
                JSON,
                Event,
                "A folder was opened or closed: {\"id\": id, \"expanded\": true}.",
            ),
            port(
                "click",
                EVENTS,
                Event,
                "Any click on a row, the same one again too; hit is its id.",
            ),
        ],
        props: &[
            prop(
                "source",
                PropType::Json,
                "Items as in vnd.pipeui.tree+json (or a files list), shown until value delivers some.",
            ),
            prop(
                "expand",
                PropType::Integer { min: 1, max: 32 },
                "How many levels show at first: 1 (default) the top level, its folders closed; 2 opens those, and so on.",
            ),
            prop(
                "root",
                PropType::String,
                "A row above everything, such as the project's name, that folds the whole tree.",
            ),
            prop(
                "empty",
                PropType::String,
                "What to show when there are no items.",
            ),
            HEIGHT,
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "tree", "id": "files", "root": "my-app", "height": 360}"#,
    },
    ElementSpec {
        kind: "log",
        summary: "Streaming text output, ANSI colors kept, following the end.",
        accepts: &[
            port(
                "append",
                &["text/plain", "text/x-ansi"],
                Stream,
                "Text to add at the end.",
            ),
            port("clear", ANY, Event, "Empty it."),
        ],
        emits: CLICK_ONLY,
        props: &[
            HEIGHT,
            FILL,
            prop(
                "max_lines",
                PropType::Integer {
                    min: 100,
                    max: 1_000_000,
                },
                "Lines kept before the oldest are dropped (default 10000).",
            ),
            prop(
                "follow",
                PropType::Bool,
                "Keep the end in view (default true).",
            ),
            prop("wrap", PropType::Bool, "Wrap long lines."),
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "log", "id": "log", "height": 240}"#,
    },
    ElementSpec {
        kind: "progress",
        summary: "A progress bar, or a spinner while indeterminate.",
        accepts: &[port(
            "value",
            &[PROGRESS, RUN],
            Value,
            "Progress, or a command's run state (busy while running).",
        )],
        emits: CLICK_ONLY,
        props: &[prop("label", PropType::String, "What is in progress.")],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "progress", "id": "busy"}"#,
    },
    ElementSpec {
        kind: "badge",
        summary: "A short colored status label.",
        accepts: &[port(
            "value",
            &[STATUS, RUN, "text/plain"],
            Value,
            "A status, a command's run state (running, succeeded, or failed with its exit status), or plain text.",
        )],
        emits: CLICK_ONLY,
        props: &[
            TEXT,
            prop(
                "level",
                PropType::Enum(&["ok", "info", "warn", "error", "pending", "unknown"]),
                "Its color until value delivers a status.",
            ),
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "badge", "id": "status", "text": "Not run", "level": "unknown"}"#,
    },
    ElementSpec {
        kind: "button",
        summary: "A button; wire its click to a command's run to make it do something.",
        accepts: &[
            port(
                "busy",
                &["application/json", RUN],
                Value,
                "true, or a run state that is running, shows a spinner and disables it.",
            ),
            port("label", PLAIN, Value, "Its label."),
            port(
                "disabled",
                JSON,
                Value,
                "Whether it can be pressed (true/false).",
            ),
            port(
                "enabled",
                JSON,
                Value,
                "The opposite of disabled, which it overrides.",
            ),
        ],
        emits: &[port(
            "click",
            EVENTS,
            Event,
            "It was pressed (after confirm, when set).",
        )],
        props: &[
            LABEL,
            prop(
                "style",
                PropType::Enum(&["primary", "secondary", "danger", "plain"]),
                "How prominent it is.",
            ),
            prop(
                "confirm",
                PropType::String,
                "Ask this in a popover before emitting click.",
            ),
            prop(
                "icon",
                PropType::String,
                "An icon name shown before the label.",
            ),
            prop("disabled", PropType::Bool, "Start disabled."),
            prop(
                "value",
                PropType::Json,
                "JSON its click carries as value: an op for an editor's ops, say.",
            ),
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "button", "id": "run", "label": "Run tests", "style": "primary"}"#,
    },
    ElementSpec {
        kind: "text_input",
        summary: "A one-line or multi-line text field.",
        accepts: &[port("value", PLAIN, Value, "Set its text.")],
        emits: &[
            port(
                "value",
                PLAIN,
                Value,
                "The text, when the user presses Enter or leaves the field.",
            ),
            port("draft", PLAIN, Value, "The text after every edit."),
        ],
        props: &[
            LABEL,
            prop("placeholder", PropType::String, "Shown while it is empty."),
            prop("multiline", PropType::Bool, "Allow several lines."),
            prop(
                "secret",
                PropType::Bool,
                "Hide what is typed; never written to project files.",
            ),
            prop(
                "max_length",
                PropType::Integer {
                    min: 1,
                    max: 100_000,
                },
                "The most characters.",
            ),
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "text_input", "id": "filter", "label": "Filter", "placeholder": "name"}"#,
    },
    ElementSpec {
        kind: "number",
        summary: "A number field, or a slider.",
        accepts: &[port("value", JSON, Value, "Set the number.")],
        emits: &[port(
            "value",
            JSON,
            Value,
            "The number, when the user changes it.",
        )],
        props: &[
            LABEL,
            prop("min", PropType::Number, "The least allowed."),
            prop("max", PropType::Number, "The most allowed."),
            prop("step", PropType::Number, "The increment."),
            prop(
                "slider",
                PropType::Bool,
                "Show a slider (needs min and max).",
            ),
            prop("unit", PropType::String, "A unit shown after it."),
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "number", "id": "workers", "label": "Workers", "min": 1, "max": 16}"#,
    },
    ElementSpec {
        kind: "toggle",
        summary: "An on/off switch.",
        accepts: &[port("value", JSON, Value, "Set it (true/false).")],
        emits: &[port(
            "value",
            JSON,
            Value,
            "Whether it is on, when the user flips it.",
        )],
        props: &[LABEL],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "toggle", "id": "watch", "label": "Run on save"}"#,
    },
    ElementSpec {
        kind: "select",
        summary: "A dropdown of options.",
        accepts: &[
            port(
                "options",
                JSON,
                Value,
                "The options: strings, or {\"value\": ..., \"label\": \"...\"}.",
            ),
            port("value", JSON, Value, "Select this option's value."),
        ],
        emits: &[port("value", JSON, Value, "The chosen option's value.")],
        props: &[
            LABEL,
            prop(
                "options",
                PropType::Json,
                "The options until options delivers some.",
            ),
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "select", "id": "region", "label": "Region", "options": ["us-east-1", "eu-west-1"]}"#,
    },
    ElementSpec {
        kind: "form",
        summary: "Fields generated from a JSON Schema, validated before submit; bind it to a file source and sink to edit a real file.",
        accepts: &[
            port(
                "value",
                JSON,
                Value,
                "The value to edit (replaces the fields unless dirty); with a subject and no value piped, the subject's fields.",
            ),
            SUBJECT_PORT,
            port(
                "items",
                JSON,
                Value,
                "The items a ref:<kind> field picks from, live: {\"spell\": [\"fireball\"]}, or an items source's list (one kind, shown by each item's name or title, valued by its id). Over the items prop, kind by kind.",
            ),
            port("errors", &[ERROR], Value, "Problems to show on fields."),
            port(
                "conflict",
                ANY,
                Value,
                "The file changed on disk while edited: offer keep mine / take theirs.",
            ),
        ],
        emits: &[
            port(
                "submit",
                JSON,
                Event,
                "The edited value, valid against the schema; with a subject, {\"key\", \"fields\"} for the record it was opened with, exactly what item_update takes.",
            ),
            port(
                "draft",
                JSON,
                Value,
                "The value after every edit, valid or not; with a subject, {\"key\", \"fields\"}.",
            ),
            port(
                "dirty",
                JSON,
                Value,
                "Whether there are unsaved edits (true/false).",
            ),
        ],
        props: &[
            required(
                "schema",
                PropType::Schema,
                "The schema in schemas the value follows.",
            ),
            prop(
                "submit_label",
                PropType::String,
                "The submit button's label (default Save).",
            ),
            prop(
                "fields",
                PropType::Json,
                "Per-field hints by property: {\"token\": {\"label\": \"...\", \"help\": \"...\", \"secret\": true}}.",
            ),
            prop(
                "items",
                PropType::Json,
                "The items a field with format \"ref:<kind>\" picks from, by kind: {\"spell\": [\"fireball\", \"frost\"]}.",
            ),
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "form", "id": "config", "schema": "deploy-config"}"#,
    },
    ElementSpec {
        kind: "webview",
        summary: "A web page, only when no element fits: the panel's own page with declared ports, or a project site served live.",
        accepts: &[],
        emits: &[port(
            "ready",
            EVENTS,
            Event,
            "The page called pipeui.ready().",
        )],
        props: &[
            prop(
                "src",
                PropType::Path,
                "The page in the panel folder, such as web/index.html.",
            ),
            prop(
                "serve",
                PropType::Json,
                "Serve a project folder instead: {\"dir\": \"site\", \"page\": \"index.html\", \"live\": true}.",
            ),
            prop(
                "note",
                PropType::String,
                "Why no catalog element fits (needed with src).",
            ),
            prop(
                "capabilities",
                PropType::Json,
                "{\"network\": [\"https://...\"], \"files\": [\"data/*.json\"]}.",
            ),
            WEB_HEIGHT,
            FILL,
        ],
        surface: Surface::Web("webview"),
        children: Children::None,
        example: r#"{"kind": "webview", "serve": {"dir": "site", "page": "index.html", "live": true}, "fill": true}"#,
    },
    ElementSpec {
        kind: "live_view",
        summary: "A live view of something the panel runs that draws its own picture (a game, a simulation, a renderer, a visualiser, an editor viewport), to watch or drive; never for still pictures, charts or pages.",
        accepts: &[
            port(
                "src",
                &[SURFACE],
                Value,
                "The live view: a surface command's surface.",
            ),
            port("focus", ANY, Event, "Take keyboard focus."),
            port("capture", ANY, Event, "Take a snapshot of the frame."),
        ],
        emits: &[
            port(
                "input",
                &[SURFACE_INPUT],
                Stream,
                "The user's pointer, wheel, key and text input, in frame pixels.",
            ),
            port(
                "size",
                &[SURFACE_SIZE],
                Value,
                "The frame size it offers: how a resize reaches the app.",
            ),
            port(
                "focus",
                JSON,
                Value,
                "Whether it has keyboard focus (true/false).",
            ),
            port("snapshot", &["image/png"], Value, "The frame, for capture."),
            port(
                "state",
                &[SURFACE_STATE],
                Value,
                "How the view is doing: status, fps, dropped frames, profile, size.",
            ),
        ],
        props: &[
            prop(
                "src",
                PropType::String,
                "A command with surface, by id: pipes its surface here and this input and size back.",
            ),
            prop(
                "fit",
                PropType::Enum(&["contain", "cover", "stretch", "pixel"]),
                "How the frame fills its box (default contain).",
            ),
            prop(
                "resolution",
                PropType::String,
                "\"auto\" (default) renders at the view's size; \"WxH\" fixes it.",
            ),
            prop(
                "focus_on",
                PropType::Enum(&["click", "hover"]),
                "What gives it keyboard focus (default click).",
            ),
            prop(
                "placeholder",
                PropType::String,
                "What it says before the first frame.",
            ),
            WEB_HEIGHT,
            FILL,
            prop(
                "interactive",
                PropType::Bool,
                "Send input to the app (default true); false is a view-only mirror.",
            ),
        ],
        surface: Surface::Native,
        children: Children::None,
        example: r#"{"kind": "live_view", "id": "view", "src": "preview", "fill": true}"#,
    },
];
