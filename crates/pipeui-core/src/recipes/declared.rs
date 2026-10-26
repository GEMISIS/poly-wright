//! Each recipe's own parameters ([`Param`]), beside the title and
//! description every recipe takes. A test holds every place a parameter
//! names to be in its recipe, and the recipe's own value there to fit the
//! parameter's schema.

use super::params::{ARGV_SCHEMA, PATH_SCHEMA, Param};
use super::shapes::{DOC_TABS_SCHEMA, Shape};

/// A parameter that is a project file's path.
pub(super) const fn path(
    name: &'static str,
    description: &'static str,
    at: &'static [&'static str],
) -> Param {
    Param {
        name,
        description,
        schema: PATH_SCHEMA,
        at,
        retests: &[],
        shape: None,
    }
}

/// A parameter that is a command's argv.
pub(super) const fn argv(
    name: &'static str,
    description: &'static str,
    at: &'static [&'static str],
) -> Param {
    Param {
        name,
        description,
        schema: ARGV_SCHEMA,
        at,
        retests: &[],
        shape: None,
    }
}

/// `check-runner`.
pub(super) const CHECK_RUNNER: &[Param] = &[argv(
    "command",
    "The check's exact argv; it prints the JSON summary the recipe parses.",
    &["/commands/check/argv"],
)];

/// `test-results`.
pub(super) const TEST_RESULTS: &[Param] = &[argv(
    "command",
    "The test command's exact argv.",
    &["/commands/tests/argv"],
)];

/// `config-editor`.
pub(super) const CONFIG_EDITOR: &[Param] = &[
    path(
        "path",
        "The JSON settings file the form edits.",
        &["/sources/settings-file/path", "/sinks/settings-save/path"],
    ),
    Param {
        name: "fields",
        description: "The settings file's JSON Schema (an object schema), which the form's fields follow.",
        schema: r#"{"type": "object"}"#,
        at: &["/schemas/settings"],
        retests: &[],
        shape: None,
    },
];

/// `publish-runner`.
pub(super) const PUBLISH_RUNNER: &[Param] = &[path(
    "path",
    "The publish config file the form edits.",
    &["/sources/config-file/path", "/sinks/config-save/path"],
)];

/// `content-pipeline`.
pub(super) const CONTENT_PIPELINE: &[Param] = &[
    path(
        "path",
        "The JSON file holding the items, {\"items\": [...]}.",
        &["/sources/pipeline-file/path", "/sinks/pipeline-save/path"],
    ),
    Param {
        name: "stages",
        description: "The stages an item moves through, in order.",
        schema: r#"{"type": "array", "items": {"type": "string"}, "minItems": 1}"#,
        at: &[
            "/transforms/board-view/config/stages",
            "/transforms/pick-item/config/stages",
            "/schemas/item/properties/stage/enum",
        ],
        retests: &["board-view"],
        shape: None,
    },
];

/// `reading-list`.
pub(super) const READING_LIST: &[Param] = &[path(
    "path",
    "The JSON file listing the sources.",
    &["/sources/reading-file/path"],
)];

/// `metrics`.
pub(super) const METRICS: &[Param] = &[
    path(
        "path",
        "The CSV file charted.",
        &["/sources/metrics-file/path"],
    ),
    Param {
        name: "label",
        description: "The CSV column that labels each row (a date, a run).",
        schema: r#"{"type": "string", "minLength": 1}"#,
        at: &["/transforms/series/config/label"],
        retests: &["series"],
        shape: None,
    },
];

/// `log-tail`.
pub(super) const LOG_TAIL: &[Param] = &[path(
    "path",
    "The log file followed.",
    &["/sources/app-log/path"],
)];

/// `json-table`.
pub(super) const JSON_TABLE: &[Param] = &[
    path(
        "path",
        "The JSON file holding the array.",
        &["/sources/items-file/path"],
    ),
    Param {
        name: "pointer",
        description: "Where the array is in the file, as a JSON Pointer (\"/items\").",
        schema: r#"{"type": "string"}"#,
        at: &["/transforms/items/config/pointer"],
        retests: &["items"],
        shape: None,
    },
];

/// `roadmap`.
pub(super) const ROADMAP: &[Param] = &[path(
    "path",
    "The JSON file holding the milestones.",
    &["/sources/roadmap-file/path"],
)];

/// `architecture-graph`.
pub(super) const ARCHITECTURE_GRAPH: &[Param] = &[path(
    "path",
    "The Mermaid flowchart file drawn.",
    &["/sources/diagram/path"],
)];

/// `app-mock`.
pub(super) const APP_MOCK: &[Param] = &[Param {
    name: "source",
    description: "The source file the interface is drawn from.",
    schema: PATH_SCHEMA,
    at: &[
        "/sources/ui-code/path",
        "/transforms/change-request/config/source",
    ],
    retests: &["change-request"],
    shape: None,
}];

/// `live-preview`.
pub(super) const LIVE_PREVIEW: &[Param] = &[argv(
    "command",
    "The exact argv that runs what the project draws, with its live view client.",
    &["/commands/preview/argv"],
)];

/// `level-editor`.
pub(super) const LEVEL_EDITOR: &[Param] = &[
    argv(
        "command",
        "The exact argv that runs the project's editor, with its live view client.",
        &["/commands/editor/argv"],
    ),
    path(
        "path",
        "The JSON file the entity form saves to.",
        &["/sinks/save/path"],
    ),
];

/// `sprite-editor`.
pub(super) const SPRITE_EDITOR: &[Param] = &[
    Param {
        name: "path",
        description: "The PNG picture edited.",
        schema: PATH_SCHEMA,
        at: &[
            "/sinks/file/path",
            "/ui/children/2/src",
            "/transforms/regenerate-request/config/picture",
        ],
        retests: &["regenerate-request"],
        shape: None,
    },
    Param {
        name: "size",
        description: "A new picture's size, \"WxH\" pixels.",
        schema: r#"{"type": "string", "pattern": "^[0-9]+x[0-9]+$"}"#,
        at: &["/ui/children/2/size"],
        retests: &[],
        shape: None,
    },
];

/// `tile-map`.
pub(super) const TILE_MAP: &[Param] = &[path(
    "path",
    "The JSON map document edited.",
    &["/sources/level/path", "/sinks/file/path"],
)];

/// `clip-timeline`.
pub(super) const CLIP_TIMELINE: &[Param] = &[path(
    "path",
    "The JSON edit list (lanes document) edited.",
    &["/sources/list/path", "/sinks/file/path"],
)];

/// `docs-viewer`.
pub(super) const DOCS_VIEWER: &[Param] = &[Param {
    name: "docs",
    description: "The docs to read, a tab each, in order: each doc the project has, by its tab's label and its path (README.md, docs/...). The table of every doc follows them.",
    schema: DOC_TABS_SCHEMA,
    at: &[],
    retests: &[],
    shape: Some(Shape::DocTabs),
}];
