//! The panel designer's answers, as Leviath checks them.
//!
//! The planner hands back a brief per panel
//! ([`polywright_backend::tools::PanelsPlanned`]). A builder submits one
//! panel as `{id, title, description, pipeui}`, with the pipeui catalog's
//! document schema for `pipeui`, so Leviath refuses a malformed panel and
//! the builder fixes it before PolyWright ever reads it. The panel builder
//! ends with a [`polywright_backend::tools::PanelsDesigned`].

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

/// The JSON Schema dialect of both answers.
const DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";

/// `document`, a schema resource of its own, ready to sit under a property
/// of another schema: without its `$schema` (only a resource's root may name
/// its dialect) and its `$defs`, which come back to move up to the new root,
/// where its `#/$defs/...` references still find them.
///
/// Its looping definitions come back [`unrolled`] to [`NESTING`] levels: no
/// model API takes a schema that refers back to itself.
pub(crate) fn hoisted(document: Value) -> (Value, Option<Value>) {
    let mut document = unrolled(document, 2 * NESTING);
    let defs = document.as_object_mut().and_then(|fields| {
        fields.remove("$schema");
        fields.remove("$defs")
    });
    (document, defs)
}

/// How deeply the element tree a model is given nests: a container and
/// its children are two references deep, an element and then its kind.
const NESTING: usize = 8;

/// `document` with each `$defs` entry that refers back to itself (an
/// element whose children are elements) copied out to `depth` references
/// deep, the copy at the bottom standing in for anything with an open
/// object. That bottom is never checked here; PolyWright checks the whole
/// panel when it arrives. Copies nothing refers to are left out.
pub(crate) fn unrolled(document: Value, depth: usize) -> Value {
    let Value::Object(mut fields) = document else {
        return document;
    };
    let defs = match fields.remove("$defs") {
        Some(Value::Object(defs)) => defs,
        other => {
            fields.extend(other.map(|defs| ("$defs".to_string(), defs)));
            return Value::Object(fields);
        }
    };
    let document = Value::Object(fields);
    let looping: BTreeSet<String> = defs
        .iter()
        .filter(|(name, def)| reaches(&defs, def).contains(*name))
        .map(|(name, _)| name.clone())
        .collect();
    let mut copies = Map::new();
    for (name, def) in &defs {
        if looping.contains(name) {
            for level in 0..depth {
                let copy = renamed(def, level + 1, depth, &looping);
                copies.insert(format!("{name}.{level}"), copy);
            }
        } else {
            copies.insert(name.clone(), renamed(def, 0, depth, &looping));
        }
    }
    let document = renamed(&document, 0, depth, &looping);
    let used = reaches(&copies, &document);
    copies.retain(|name, _| used.contains(name));
    with_defs(document, Some(Value::Object(copies)))
}

/// The `$defs` names `value` refers to, directly or through `defs`.
fn reaches(defs: &Map<String, Value>, value: &Value) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut todo = refs(value);
    while let Some(name) = todo.pop() {
        if let Some(def) = defs.get(&name)
            && seen.insert(name)
        {
            todo.extend(refs(def));
        }
    }
    seen
}

/// The `$defs` names `value` refers to directly.
fn refs(value: &Value) -> Vec<String> {
    match value {
        Value::Object(fields) => {
            let own = fields
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(def_name);
            own.into_iter()
                .chain(fields.values().flat_map(refs))
                .collect()
        }
        Value::Array(items) => items.iter().flat_map(refs).collect(),
        _ => Vec::new(),
    }
}

/// The `$defs` name a `$ref` points into, if it points into `$defs`.
fn def_name(reference: &str) -> Option<String> {
    let rest = reference.strip_prefix("#/$defs/")?;
    rest.split('/').next().map(str::to_string)
}

/// `value` with each reference to a `looping` definition pointed at its
/// copy at `level`, or, at `depth`, replaced with an open object.
fn renamed(value: &Value, level: usize, depth: usize, looping: &BTreeSet<String>) -> Value {
    match value {
        Value::Object(fields) => {
            let target = fields
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(def_name);
            match target.filter(|name| looping.contains(name)) {
                Some(_) if level == depth => json!({
                    "type": "object",
                    "description": "Nested too deeply to describe here; it is checked when the panel arrives."
                }),
                Some(name) => {
                    let mut fields = fields.clone();
                    let reference = fields["$ref"].as_str().unwrap_or_default();
                    let rest = reference
                        .strip_prefix("#/$defs/")
                        .and_then(|rest| rest.strip_prefix(&name));
                    let rest = rest.unwrap_or_default();
                    let to = format!("#/$defs/{name}.{level}{rest}");
                    fields.insert("$ref".to_string(), Value::String(to));
                    Value::Object(fields)
                }
                None => Value::Object(
                    fields
                        .iter()
                        .map(|(key, field)| (key.clone(), renamed(field, level, depth, looping)))
                        .collect(),
                ),
            }
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| renamed(item, level, depth, looping))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `schema` with `defs`, when there are any, as its `$defs`.
pub(crate) fn with_defs(mut schema: Value, defs: Option<Value>) -> Value {
    if let (Some(fields), Some(defs)) = (schema.as_object_mut(), defs) {
        fields.insert("$defs".to_string(), defs);
    }
    schema
}

/// A builder's answer: `{id, title, description, pipeui}`, where `pipeui`
/// is a panel document as `document`, the catalog's document schema,
/// describes it.
pub(crate) fn panel_built(document: Value) -> Value {
    let (document, defs) = hoisted(document);
    let text = |description: &str| json!({"type": "string", "description": description});
    let schema = json!({
        "$schema": DIALECT,
        "type": "object",
        "properties": {
            "id": {
                "type": "string",
                "pattern": "^[a-z0-9-]{1,64}$",
                "description": "The id the brief gives: 1-64 lowercase letters, digits and dashes."
            },
            "title": text("The title the brief gives, shown in the panel list."),
            "description": text("What the panel is for, in one line."),
            "pipeui": document
        },
        "required": ["id", "title", "pipeui"],
        "additionalProperties": false
    });
    with_defs(schema, defs)
}

/// The planner's answer: a `PanelsPlanned`, a brief for each panel.
pub(crate) fn panels_planned() -> Value {
    let text = |description: &str| json!({"type": "string", "description": description});
    json!({
        "$schema": DIALECT,
        "type": "object",
        "properties": {
            "panels": {
                "type": "array",
                "description": "Every planned panel, in the order it should appear.",
                "items": {
                    "type": "object",
                    "properties": {
                        "id": {
                            "type": "string",
                            "pattern": "^[a-z0-9-]{1,64}$",
                            "description": "1-64 lowercase letters, digits and dashes; it names the panel's file."
                        },
                        "title": text("The panel's title, in a word or two."),
                        "brief": text("Everything its builder needs, standing alone: the purpose; the elements it shows; every file it reads and writes, with its exact path and the JSON Schema (or shape) of each JSON file; every command, with its exact argv and its category; every transform, with its input and output media types; any webview and why nothing native fits; and where it is kept."),
                        "facts": text("The project facts its builder needs: the product, the parts and their files, the commands."),
                        "recipe": text("The id of the recipe it starts from, or empty when none fits.")
                    },
                    "required": ["id", "title", "brief"],
                    "additionalProperties": false
                }
            },
            "notes": text("What the user should know about the plan, in a sentence or two.")
        },
        "required": ["panels"],
        "additionalProperties": false
    })
}

/// The builder's answer: a `PanelsDesigned`.
pub(crate) fn panels_designed() -> Value {
    let text = json!({"type": "string"});
    let entry = |second: &str| {
        json!({
            "type": "object",
            "properties": { "id": text, second: text },
            "required": ["id", second],
            "additionalProperties": false
        })
    };
    json!({
        "$schema": DIALECT,
        "type": "object",
        "properties": {
            "panels": {
                "type": "array",
                "items": entry("title"),
                "description": "Every panel a builder submitted."
            },
            "failed": {
                "type": "array",
                "items": entry("why"),
                "description": "Every panel planned but not built, and why."
            },
            "notes": {
                "type": "string",
                "description": "What the user should know, in a sentence or two."
            }
        },
        "required": ["panels", "failed"],
        "additionalProperties": false
    })
}
