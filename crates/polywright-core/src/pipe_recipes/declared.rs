//! The item and task recipes' own parameters: the kind of items they edit,
//! the agent that makes them, and what their lists show. A test holds
//! every place a parameter names to be in its recipe.

use pipeui_core::recipes::Param;
use pipeui_core::recipes::params::ID_SCHEMA;

/// The kind a recipe edits, at `at`: its `edits` and its items sources'
/// and sinks' `of`.
pub(super) const fn kind(at: &'static [&'static str]) -> Param {
    Param {
        name: "kind",
        description: "The kind of the project's items it edits, by id.",
        schema: ID_SCHEMA,
        at,
        retests: &[],
        shape: None,
    }
}

/// The agent a recipe's dispatches start and its badge follows, at `at`.
pub(super) const fn agent(at: &'static [&'static str]) -> Param {
    Param {
        name: "agent",
        description: "The agent that makes this kind's items, by id: Generate new and Regenerate start it.",
        schema: ID_SCHEMA,
        at,
        retests: &[],
        shape: None,
    }
}

/// The selection's columns, for a recipe whose list shows them.
const COLUMNS: Param = Param {
    name: "columns",
    description: "The list's columns: [{\"key\": field, \"label\"}], or {\"key\", \"label\", \"slot\"} for whether a part is made.",
    schema: r#"{"type": "array", "minItems": 1, "items": {"type": "object", "required": ["key"], "properties": {"key": {"type": "string"}, "label": {"type": "string"}, "slot": {"type": "string"}}, "additionalProperties": false}}"#,
    at: &["/transforms/open/config/columns"],
    retests: &["open"],
    shape: None,
};

/// The part slot a recipe's editor edits.
pub(super) const fn slot(at: &'static [&'static str], retests: &'static [&'static str]) -> Param {
    Param {
        name: "slot",
        description: "The part slot of the kind its editor edits (the picture's, the map's, the edit list's).",
        schema: ID_SCHEMA,
        at,
        retests,
        shape: None,
    }
}

/// The kind's fields, for a form.
const FIELDS: Param = Param {
    name: "fields",
    description: "The kind's fields as a JSON Schema (an object schema), which the form follows.",
    schema: r#"{"type": "object"}"#,
    at: &["/schemas/fields"],
    retests: &[],
    shape: None,
};

/// `item-board`.
pub(super) const ITEM_BOARD: &[Param] = &[
    kind(&["/edits/0", "/sources/entries/of"]),
    agent(&[
        "/sources/maker/agent",
        "/sinks/make-new/agent",
        "/sinks/make-again/agent",
    ]),
];

/// `item-editor`.
pub(super) const ITEM_EDITOR: &[Param] = &[
    kind(&[
        "/edits/0",
        "/sources/entries/of",
        "/sinks/update/of",
        "/sinks/create/of",
        "/sinks/remove-it/of",
    ]),
    FIELDS,
];

/// `timeline`.
pub(super) const TIMELINE: &[Param] = &[kind(&[
    "/edits/0",
    "/sources/entries/of",
    "/sinks/add-one/of",
    "/sinks/move-a/of",
    "/sinks/move-b/of",
])];

/// `item-sprite-editor`.
pub(super) const ITEM_SPRITE_EDITOR: &[Param] = &[
    kind(&["/edits/0", "/sources/entries/of", "/sinks/part/of"]),
    agent(&[
        "/sources/maker/agent",
        "/sinks/make-new/agent",
        "/sinks/make-again/agent",
    ]),
    slot(
        &[
            "/transforms/open/config/slot",
            "/transforms/current/config/slot",
        ],
        &["open", "current"],
    ),
    COLUMNS,
    Param {
        name: "size",
        description: "A new picture's size, \"WxH\" pixels.",
        schema: r#"{"type": "string", "pattern": "^[0-9]+x[0-9]+$"}"#,
        at: &["/ui/children/3/children/1/children/3/size"],
        retests: &[],
        shape: None,
    },
];

/// `item-map-editor`.
pub(super) const ITEM_MAP_EDITOR: &[Param] = &[
    kind(&[
        "/edits/0",
        "/sources/entries/of",
        "/sinks/part/of",
        "/sinks/relink/of",
    ]),
    Param {
        name: "tiles",
        description: "The kind whose pictures are the map's tiles, by id.",
        schema: ID_SCHEMA,
        at: &["/sources/sheets/of"],
        retests: &[],
        shape: None,
    },
    agent(&[
        "/sources/maker/agent",
        "/sinks/make-new/agent",
        "/sinks/make-again/agent",
    ]),
    slot(
        &[
            "/transforms/open/config/slot",
            "/transforms/current/config/slot",
        ],
        &["open", "current"],
    ),
    COLUMNS,
];

/// `item-clip-timeline`.
pub(super) const ITEM_CLIP_TIMELINE: &[Param] = &[
    kind(&[
        "/edits/0",
        "/sources/entries/of",
        "/sinks/part/of",
        "/sinks/create/of",
    ]),
    Param {
        name: "media",
        description: "The kind whose clips, pictures and sounds are cut in, by id.",
        schema: ID_SCHEMA,
        at: &["/sources/media-items/of"],
        retests: &[],
        shape: None,
    },
    agent(&["/sources/maker/agent", "/sinks/render/agent"]),
    slot(
        &[
            "/transforms/open/config/slot",
            "/transforms/current/config/slot",
        ],
        &["open", "current"],
    ),
];

/// `task-board`.
pub(super) const TASK_BOARD: &[Param] = &[Param {
    name: "agent",
    description: "The agent whose tasks it lists, by id.",
    schema: ID_SCHEMA,
    at: &["/sources/work/agent"],
    retests: &[],
    shape: None,
}];
