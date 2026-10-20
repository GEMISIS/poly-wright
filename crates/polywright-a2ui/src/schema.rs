//! The JSON Schema of a view document; see [`crate::json_schema`].
//!
//! It is built from small pieces so each bound value spells out its three
//! forms in place: no `$ref`, so the schema still means the same thing when
//! it is embedded in a tool's parameters or a structured output. It uses
//! only `type`, `enum`, `const`, `properties`, `required`, `items`, `anyOf`,
//! `additionalProperties`, `minItems`, `maxItems`, `minLength`, `pattern`,
//! `minimum`, `maximum` and `description`, which every provider and
//! validator PolyWright works with accepts.

use serde_json::{Value, json};

use crate::media::{MAX_IMAGE_HEIGHT, MIN_IMAGE_HEIGHT};
use crate::web::{MAX_FILES, MAX_HEIGHT, MAX_ORIGINS, MIN_HEIGHT};
use crate::{MAX_COMPONENTS, MAX_SERIES};

/// The whole document.
pub(crate) fn document() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "A2UI view",
        "description": "A view: a flat list of components, one with the id \"root\", and the data their bindings read. A bound value is a literal, {\"path\": \"/json/pointer\"} into data, or {\"file\": \"docs/x.md\"} (optionally with \"path\" into the file read as JSON).",
        "type": "object",
        "required": ["components"],
        "properties": {
            "components": {
                "type": "array",
                "minItems": 1,
                "maxItems": MAX_COMPONENTS,
                "items": component()
            },
            "data": {"type": ["object", "null"]}
        }
    })
}

/// One component: an id, a supported type, and that type's properties.
fn component() -> Value {
    let types: Vec<&str> = TYPES.iter().map(|(name, _)| *name).collect();
    let branches: Vec<Value> = TYPES
        .iter()
        .map(|(name, branch)| {
            let mut branch = branch();
            branch["properties"]["component"] = json!({"const": name});
            branch
        })
        .collect();
    json!({
        "type": "object",
        "required": ["id", "component"],
        "properties": {
            "id": {"type": "string", "minLength": 1, "pattern": "^[^#]+$"},
            "component": {"enum": types}
        },
        "anyOf": branches
    })
}

/// A component type's branch: its properties and the ones it requires.
type Branch = fn() -> Value;

/// Every component type, with its branch.
const TYPES: [(&str, Branch); 21] = [
    ("Text", text),
    ("Button", button),
    ("Row", container),
    ("Column", container),
    ("List", container),
    ("Card", card),
    ("Divider", divider),
    ("CheckBox", checkbox),
    ("TextField", text_field),
    ("Slider", slider),
    ("Markdown", markdown),
    ("Diagram", diagram),
    ("Table", table),
    ("Chart", chart),
    ("Progress", progress),
    ("Badge", badge),
    ("Tabs", tabs),
    ("Image", image),
    ("WebView", web_view),
    ("Model3D", model_3d),
    ("Video", video),
];

/// A component type's `properties`, requiring `required`.
fn props(properties: Value, required: &[&str]) -> Value {
    json!({"properties": properties, "required": required})
}

fn text() -> Value {
    props(
        json!({
            "text": bound(json!({"type": ["string", "number", "boolean"]})),
            "variant": {"enum": ["h1", "h2", "body", "caption"]}
        }),
        &["text"],
    )
}

fn button() -> Value {
    props(
        json!({
            "label": bound(json!({"type": ["string", "number", "boolean"]})),
            "primary": {"type": "boolean"},
            "action": {
                "anyOf": [
                    {
                        "type": "object",
                        "required": ["event"],
                        "properties": {
                            "event": {
                                "type": "object",
                                "required": ["name"],
                                "properties": {
                                    "name": {"type": "string", "minLength": 1},
                                    "context": {"type": "object"}
                                }
                            }
                        }
                    },
                    {
                        "type": "object",
                        "required": ["set"],
                        "properties": {
                            "set": {
                                "type": "object",
                                "required": ["path"],
                                "properties": {"path": target(), "from": target()}
                            }
                        }
                    },
                    {
                        "type": "object",
                        "required": ["toggle"],
                        "properties": {"toggle": target()}
                    }
                ],
                "description": "Send an event to the Project Agent, or write the panel's data with no model call: set a value (or copy one with from), or toggle a boolean."
            }
        }),
        &["label"],
    )
}

fn container() -> Value {
    props(
        json!({
            "children": {
                "anyOf": [
                    {"type": "array", "items": {"type": "string"}},
                    {
                        "type": "object",
                        "required": ["path", "componentId"],
                        "properties": {
                            "file": {"type": "string", "minLength": 1, "description": "A project file holding the array, read as JSON; inside the template, relative paths read its item."},
                            "path": {"type": "string"},
                            "componentId": {"type": "string"}
                        }
                    }
                ]
            }
        }),
        &["children"],
    )
}

fn card() -> Value {
    props(json!({"child": {"type": "string"}}), &["child"])
}

fn divider() -> Value {
    props(json!({}), &[])
}

fn checkbox() -> Value {
    props(
        json!({
            "label": bound(json!({"type": ["string", "number", "boolean"]})),
            "value": bound(json!({"type": "boolean"}))
        }),
        &["label", "value"],
    )
}

fn text_field() -> Value {
    props(
        json!({
            "label": bound(json!({"type": ["string", "number", "boolean"]})),
            "value": bound(json!({"type": "string"}))
        }),
        &["label", "value"],
    )
}

fn slider() -> Value {
    props(
        json!({
            "value": bound(json!({"type": "number"})),
            "min": bound(json!({"type": "number"})),
            "max": bound(json!({"type": "number"})),
            "step": {"type": "number", "minimum": 0},
            "label": bound(json!({"type": ["string", "number", "boolean"]}))
        }),
        &["value", "min", "max"],
    )
}

/// A place a control writes: a data path, or a binding with a pointer.
fn target() -> Value {
    json!({
        "anyOf": [
            {"type": "string"},
            {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "file": {"type": "string", "minLength": 1},
                    "path": {"type": "string"}
                }
            }
        ]
    })
}

fn markdown() -> Value {
    props(json!({"text": bound(json!({"type": "string"}))}), &["text"])
}

fn diagram() -> Value {
    props(
        json!({
            "source": bound(json!({"type": "string", "description": "A Mermaid flowchart."})),
            "details": {
                "type": "object",
                "description": "More about each node, keyed by Mermaid node id.",
                "additionalProperties": {
                    "type": "object",
                    "properties": {
                        "text": {"type": "string"},
                        "file": {"type": "string"},
                        "panel": {"type": "string"}
                    }
                }
            }
        }),
        &["source"],
    )
}

fn table() -> Value {
    props(
        json!({
            "columns": {
                "type": "array",
                "minItems": 1,
                "items": {
                    "type": "object",
                    "required": ["key", "label"],
                    "properties": {
                        "key": {"type": "string"},
                        "label": {"type": "string"}
                    }
                }
            },
            "rows": bound(json!({"type": "array", "items": {"type": "object"}}))
        }),
        &["columns", "rows"],
    )
}

fn chart() -> Value {
    props(
        json!({
            "kind": {"enum": ["bar", "line"]},
            "labels": bound(json!({
                "type": "array",
                "items": {"type": ["string", "number", "boolean"]}
            })),
            "series": {
                "type": "array",
                "minItems": 1,
                "maxItems": MAX_SERIES,
                "items": {
                    "type": "object",
                    "required": ["name", "values"],
                    "properties": {
                        "name": {"type": "string"},
                        "values": bound(json!({
                            "type": "array",
                            "items": {"type": ["number", "null"]}
                        }))
                    }
                }
            }
        }),
        &["kind", "labels", "series"],
    )
}

fn progress() -> Value {
    props(
        json!({
            "value": bound(json!({"type": "number", "minimum": 0, "maximum": 1})),
            "label": bound(json!({"type": ["string", "number", "boolean"]}))
        }),
        &["value"],
    )
}

fn badge() -> Value {
    props(
        json!({
            "text": bound(json!({"type": ["string", "number", "boolean"]})),
            "tone": {"enum": ["neutral", "accent", "success", "warning", "danger"]}
        }),
        &["text"],
    )
}

fn tabs() -> Value {
    props(
        json!({
            "tabs": {
                "type": "array",
                "minItems": 1,
                "items": {
                    "type": "object",
                    "required": ["label", "child"],
                    "properties": {
                        "label": {"type": "string"},
                        "child": {"type": "string"}
                    }
                }
            }
        }),
        &["tabs"],
    )
}

fn image() -> Value {
    props(
        json!({
            "src": {
                "anyOf": [
                    {"type": "string", "minLength": 1},
                    {
                        "type": "object",
                        "required": ["path"],
                        "properties": {"path": {"type": "string"}}
                    },
                    {
                        "type": "object",
                        "required": ["file"],
                        "properties": {
                            "file": {"type": "string", "minLength": 1},
                            "path": {"type": "string"}
                        }
                    }
                ],
                "description": "A .png, .jpg, .jpeg, .gif or .webp file in the project, or a binding that reads one's path."
            },
            "alt": bound(json!({"type": ["string", "number", "boolean"]})),
            "caption": bound(json!({"type": ["string", "number", "boolean"]})),
            "fit": {"enum": ["contain", "cover"]},
            "height": {
                "type": "number",
                "minimum": MIN_IMAGE_HEIGHT,
                "maximum": MAX_IMAGE_HEIGHT,
                "description": "Logical pixels; without it the image keeps its own shape at the container's width."
            }
        }),
        &["src", "alt"],
    )
}

/// A project file, as `"path"` or `{"file": "path"}`, described as `what`.
fn project_file(what: &str) -> Value {
    json!({
        "anyOf": [
            {"type": "string", "minLength": 1},
            {
                "type": "object",
                "required": ["file"],
                "additionalProperties": false,
                "properties": {"file": {"type": "string", "minLength": 1}}
            }
        ],
        "description": what
    })
}

fn video() -> Value {
    props(
        sized(json!({
            "file": project_file("A .mp4, .m4v, .mov or .webm file in the project."),
            "poster": project_file("An image file in the project, shown before it plays."),
            "controls": {"type": "boolean"},
            "muted": {"type": "boolean"},
            "trim": {"type": "boolean", "description": "Show trim handles for the in and out points."},
            "bind": {
                "type": "object",
                "additionalProperties": false,
                "description": "Playback, two ways: each a data path, or a file binding with a pointer.",
                "properties": {
                    "time": target(),
                    "playing": target(),
                    "in": target(),
                    "out": target(),
                    "rate": target(),
                    "muted": target()
                }
            }
        })),
        &["file"],
    )
}

/// A web view's or 3D model's `height` and `aspect` (give one, or neither).
fn sized(mut properties: Value) -> Value {
    properties["height"] = json!({
        "type": "number",
        "minimum": MIN_HEIGHT,
        "maximum": MAX_HEIGHT,
        "description": "Logical pixels; default 360. Give height or aspect, not both."
    });
    properties["aspect"] = json!({"enum": ["16:9", "4:3", "1:1"]});
    properties
}

fn web_view() -> Value {
    props(
        sized(json!({
            "src": {
                "type": "string",
                "minLength": 1,
                "description": "The page: an .html file in the panel's own folder, .polywright/panels/<panel-id>/."
            },
            "note": {
                "type": "string",
                "minLength": 1,
                "description": "Why no native component fits."
            },
            "capabilities": {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "network": {
                        "type": "array",
                        "maxItems": MAX_ORIGINS,
                        "items": {"type": "string", "description": "An https origin, such as https://tile.openstreetmap.org."}
                    },
                    "files": {
                        "type": "array",
                        "maxItems": MAX_FILES,
                        "items": {"type": "string", "minLength": 1, "description": "A project path or glob, such as models/**/*.glb."}
                    }
                }
            }
        })),
        &["src", "note"],
    )
}

fn model_3d() -> Value {
    props(
        sized(json!({
            "file": project_file("A .glb, .gltf, .obj or .stl file in the project."),
            "toolbar": {"type": "boolean"},
            "details": {
                "type": "object",
                "description": "More about each part, keyed by mesh or node name.",
                "additionalProperties": {
                    "type": "object",
                    "properties": {
                        "text": {"type": "string"},
                        "file": {"type": "string"},
                        "panel": {"type": "string"}
                    }
                }
            }
        })),
        &["file"],
    )
}

/// A bound value: the `literal` itself, a `{"path"}` binding into data, or a
/// `{"file"}` binding to a project file.
fn bound(literal: Value) -> Value {
    json!({
        "anyOf": [
            literal,
            {
                "type": "object",
                "required": ["path"],
                "properties": {"path": {"type": "string"}}
            },
            {
                "type": "object",
                "required": ["file"],
                "properties": {
                    "file": {"type": "string", "minLength": 1},
                    "path": {"type": "string"}
                }
            }
        ]
    })
}
