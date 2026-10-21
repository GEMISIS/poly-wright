//! The JSON Schema (2020-12) of a whole panel document, generated from the
//! shape tables and the catalog, self-contained (only local `$ref`s), so it
//! works as a tool's input schema. It uses only the keywords
//! [`crate::schema`] supports, and every recipe validates against it.

use serde_json::{Map, Value, json};

use super::shape::{self, CAPABILITIES, Field, GRAPH_EDIT, Key, SERVE, Ty, Variant};
use super::{Catalog, Children, ElementSpec, PropType};

/// The pattern of a node or port id.
pub const ID_PATTERN: &str = "^[a-z][a-z0-9_-]{0,63}$";

/// The pattern of a `node.port` reference.
pub const PORT_REF_PATTERN: &str = "^[a-z][a-z0-9_-]{0,63}\\.[a-z][a-z0-9_-]{0,63}$";

/// The whole document's schema.
pub(super) fn document(catalog: &Catalog) -> Value {
    let mut defs = Map::new();
    let kinds: Vec<Value> = catalog
        .specs()
        .iter()
        .map(|spec| json!({"$ref": format!("#/$defs/element-{}", spec.kind)}))
        .collect();
    defs.insert(
        "element".to_owned(),
        json!({"description": "One element: a catalog kind and its props.", "oneOf": kinds}),
    );
    for spec in catalog.specs() {
        defs.insert(format!("element-{}", spec.kind), element(spec));
    }
    defs.insert(
        "port".to_owned(),
        json!({
            "description": "A port: a media type, or {\"mime\", \"mode\", \"optional\"}.",
            "anyOf": [{"type": "string"}, fields(shape::PORT_DECL)]
        }),
    );
    defs.insert(
        "test-value".to_owned(),
        json!({
            "description": "A test literal.",
            "oneOf": [
                one_key("json", json!({})),
                one_key("text", json!({"type": "string"})),
                one_key("lines", json!({"type": "array", "items": {"type": "string"}}))
            ]
        }),
    );
    let mut sources = tagged(&catalog.source_variants());
    sources["description"] = json!("Where values come from: a source, by kind.");
    defs.insert("source".to_owned(), sources);
    let mut sinks = tagged(&catalog.sink_variants());
    sinks["description"] = json!("Where values go: a sink, by kind.");
    defs.insert("sink".to_owned(), sinks);
    let targets: Vec<Value> = catalog
        .open_targets()
        .iter()
        .map(crate::open::OpenTarget::schema)
        .collect();
    defs.insert(
        "open-request".to_owned(),
        json!({
            "description": "What an open sink opens (application/vnd.pipeui.open+json), by target.",
            "oneOf": targets
        }),
    );
    let mut root = fields(shape::DOCUMENT);
    root["$schema"] = json!("https://json-schema.org/draft/2020-12/schema");
    root["title"] = json!("pipeui panel");
    root["description"] = json!(
        "A pipeui panel: an element tree, sources, transforms, commands, sinks and the pipes \
         between them."
    );
    root["$defs"] = Value::Object(defs);
    root
}

/// An object with exactly the key `key`.
fn one_key(key: &str, value: Value) -> Value {
    json!({
        "type": "object",
        "required": [key],
        "properties": {key: value},
        "additionalProperties": false
    })
}

/// An object with these fields and no others.
pub(crate) fn fields(fields: &[Field]) -> Value {
    let mut properties = Map::new();
    for field in fields {
        let mut schema = ty(field.ty);
        schema["description"] = json!(field.doc);
        properties.insert(field.name.to_owned(), schema);
    }
    let required: Vec<&str> = fields
        .iter()
        .filter(|field| field.required)
        .map(|field| field.name)
        .collect();
    json!({
        "type": "object",
        "required": required,
        "properties": properties,
        "additionalProperties": false
    })
}

/// The schema of a [`Ty`].
fn ty(of: Ty) -> Value {
    match of {
        Ty::Str | Ty::Path | Ty::Asset | Ty::Glob | Ty::Mime | Ty::Pattern => {
            json!({"type": "string"})
        }
        Ty::Text => json!({"type": "string", "minLength": 1}),
        Ty::Bool => json!({"type": "boolean"}),
        Ty::UInt { min, max } => json!({"type": "integer", "minimum": min, "maximum": max}),
        Ty::Version => json!({"const": crate::doc::VERSION}),
        Ty::PanelId => json!({"type": "string", "pattern": "^[a-z0-9-]{1,64}$"}),
        Ty::Id => json!({"type": "string", "pattern": ID_PATTERN}),
        Ty::PortRef => json!({"type": "string", "pattern": PORT_REF_PATTERN}),
        Ty::Pointer => json!({"type": "string", "pattern": "^(/.*)?$"}),
        Ty::Schema => json!({"type": ["object", "boolean"]}),
        Ty::Json => json!({}),
        Ty::Enum(allowed) | Ty::Renamed(allowed, _) => json!({"enum": allowed}),
        Ty::List(item) => json!({"type": "array", "items": ty(*item)}),
        Ty::Map(key, item) => {
            let pattern = match key {
                Key::Id => ID_PATTERN,
                Key::Env => "^[A-Za-z_][A-Za-z0-9_]*$",
            };
            json!({
                "type": "object",
                "propertyNames": {"pattern": pattern},
                "additionalProperties": ty(*item)
            })
        }
        Ty::Shape(list) => fields(list),
        Ty::Tagged(variants) => tagged(variants),
        Ty::Source => json!({"$ref": "#/$defs/source"}),
        Ty::Sink => json!({"$ref": "#/$defs/sink"}),
        Ty::PortDecl => json!({"$ref": "#/$defs/port"}),
        Ty::TestValue => json!({"$ref": "#/$defs/test-value"}),
        Ty::Element => json!({"$ref": "#/$defs/element"}),
    }
}

/// One object per kind, told apart by `kind`.
fn tagged(variants: &[Variant]) -> Value {
    let shapes: Vec<Value> = variants
        .iter()
        .map(|variant| {
            let mut schema = fields(variant.fields);
            schema["description"] = json!(variant.doc);
            schema["properties"]["kind"] = json!({"const": variant.kind});
            let required: Vec<&str> = std::iter::once("kind")
                .chain(variant.fields.iter().filter(|f| f.required).map(|f| f.name))
                .collect();
            schema["required"] = json!(required);
            schema
        })
        .collect();
    json!({"oneOf": shapes})
}

/// One element kind.
fn element(spec: &ElementSpec) -> Value {
    let mut properties = Map::new();
    properties.insert("kind".to_owned(), json!({"const": spec.kind}));
    properties.insert(
        "id".to_owned(),
        json!({"type": "string", "pattern": ID_PATTERN,
               "description": "The node id; needed only when a pipe or param names it."}),
    );
    match spec.children {
        Children::None => {}
        Children::Any => {
            properties.insert(
                "children".to_owned(),
                json!({"type": "array", "items": {"$ref": "#/$defs/element"}}),
            );
        }
        Children::Exactly(n) => {
            properties.insert(
                "children".to_owned(),
                json!({"type": "array", "items": {"$ref": "#/$defs/element"},
                       "minItems": n, "maxItems": n}),
            );
        }
    }
    if spec.kind == "webview" {
        let mut ports = fields(shape::PORTS);
        ports["description"] = json!("The page's own ports.");
        properties.insert("ports".to_owned(), ports);
    }
    for prop in spec.props {
        let mut schema = prop_type(spec.kind, prop.name, prop.ty);
        schema["description"] = json!(prop.doc);
        properties.insert(prop.name.to_owned(), schema);
    }
    let mut required = vec!["kind"];
    required.extend(spec.props.iter().filter(|p| p.required).map(|p| p.name));
    json!({
        "type": "object",
        "description": spec.summary,
        "required": required,
        "properties": properties,
        "additionalProperties": false
    })
}

/// The schema of a prop.
fn prop_type(kind: &str, name: &str, ty: PropType) -> Value {
    match (kind, name, ty) {
        ("webview", "serve", _) => fields(SERVE),
        ("webview", "capabilities", _) => fields(CAPABILITIES),
        ("graph", "edit", _) => fields(GRAPH_EDIT),
        (_, _, PropType::String | PropType::Path | PropType::Schema) => {
            json!({"type": "string"})
        }
        (_, _, PropType::Bool) => json!({"type": "boolean"}),
        (_, _, PropType::Integer { min, max }) => {
            json!({"type": "integer", "minimum": min, "maximum": max})
        }
        (_, _, PropType::Number) => json!({"type": "number"}),
        (_, _, PropType::Enum(allowed)) => json!({"enum": allowed}),
        (_, _, PropType::Globs | PropType::Strings) => {
            json!({"type": "array", "items": {"type": "string"}})
        }
        (_, _, PropType::Json) => json!({}),
    }
}
