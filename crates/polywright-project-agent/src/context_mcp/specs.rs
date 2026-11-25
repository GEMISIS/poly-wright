//! The tools' specs as `tools/list` describes them, each input schema
//! closed: every object the tools take, and every object inside one,
//! names the keys it takes (`additionalProperties: false`), so a key a
//! writer guesses is refused with the nearest one it takes
//! ([`super::args::check`]), never read as nothing.
//!
//! The schemas are in the subset `panel_spec::schema` checks, which is
//! also what checks a call against them.

use serde_json::{Value, json};

use super::{ITEM_FORMS, READ_TOOLS, tool_name};

/// What `find_items`'s `kind` names.
const KIND_OR_ITEM: &str = "A kind (\"level\"), or with id one item";

/// A closed object schema with `properties`, of which `required` are.
pub(super) fn object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

/// The placement and note every proposal may carry.
fn proposal(mut properties: Value) -> Value {
    properties["placement"] = json!({
        "type": "string", "enum": ["direct", "review"],
        "description": "direct: apply it where it says when the run is placed. review: its place is a judgment, so it waits in the user's outputs inbox. The run's default when left out."
    });
    properties["note"] =
        json!({"type": "string", "description": "What it is, in a sentence, for the user."});
    properties
}

/// A kind or an item, as a string or `{kind, id}`, described as
/// `description` says.
fn named(description: &str) -> Value {
    json!({
        "anyOf": [
            {"type": "string"},
            object(json!({"kind": {"type": "string"}, "id": {"type": "string"}}), &[]),
        ],
        "description": format!("{description}: {ITEM_FORMS}")
    })
}

/// A key, `kind/id`, for the tools that take only that form.
fn key() -> Value {
    json!({"type": "string", "description": "The item, kind/id."})
}

/// Whether the tool `name` only reads: it describes, finds, reads or
/// checks, and changes nothing, in the project or on the run's desk. A
/// proposal does not.
fn reads_only(name: &str) -> bool {
    READ_TOOLS.contains(&name)
}

/// Whether `tool`, as a stage names it (`items__find_items`), is one of
/// the store's tools that only reads.
pub fn is_read_tool(tool: &str) -> bool {
    let prefix = tool_name("");
    tool.strip_prefix(&prefix).is_some_and(reads_only)
}

/// Whether `tool`, as a stage names it, is one of the store's tools whose
/// call can be taken back or changes nothing (a two-way door): each that
/// only reads ([`is_read_tool`]), and each proposal ([`is_proposal_tool`]), which lands with its task and is
/// undone with it. The store's panel writes are not.
pub fn is_two_way_tool(tool: &str) -> bool {
    is_read_tool(tool) || is_proposal_tool(tool)
}

/// Whether `tool`, as a stage names it, is one of the store's proposals
/// (`items__propose_create`): a change the run stages on its desk, held to
/// the desk's scope, that reaches the project only when its task lands and
/// is undone with it.
pub fn is_proposal_tool(tool: &str) -> bool {
    tool.starts_with(&tool_name("propose_"))
}

/// Every tool's spec, each marked (`annotations.readOnlyHint`) by whether
/// it only reads.
pub(super) fn all_specs() -> Vec<Value> {
    let mut specs = every_spec();
    for spec in &mut specs {
        let read = reads_only(spec["name"].as_str().unwrap_or_default());
        spec["annotations"] = json!({ "readOnlyHint": read });
    }
    specs
}

/// A list of names, for a copy's fields, parts or links.
fn names() -> Value {
    json!({"type": "array", "items": {"type": "string"}})
}

/// A copy's renames of one sort: the copied item's name to the target's.
fn renames() -> Value {
    json!({"type": "object", "additionalProperties": {"type": "string"}})
}

/// Every tool's spec, unmarked.
fn every_spec() -> Vec<Value> {
    let slot = || json!({"type": "string"});
    let link = || proposal(json!({"from": key(), "link": {"type": "string"}, "to": key()}));
    vec![
        json!({"name": "describe_registry", "description": "The project's kinds (fields, files, links, identity, policy, how many items) and the shape of the link graph.", "inputSchema": object(json!({}), &[])}),
        json!({"name": "find_items", "description": "Search the items: by kind, field values, a name like this, or a file's SHA-256. Best first, each with its key and version.", "inputSchema": object(json!({
            "kind": named(KIND_OR_ITEM), "id": {"type": "string"}, "item": named("The item"), "identity": {"type": "object"},
            "name_like": {"type": "string"}, "sha256": {"type": "string"}, "limit": {"type": "integer", "minimum": 1}
        }), &[])}),
        json!({"name": "read_item", "description": "One item whole: its version, fields, files and links. Your proposals about it are held if it changes after you read it.", "inputSchema": object(json!({"item": named("The item"), "kind": {"type": "string"}, "id": {"type": "string"}}), &[])}),
        json!({"name": "describe_part", "description": "The contract an item's part holds to, as one JSON object: its spec (what to make, exactly), its file's JSON Schema and, for a tile map, its tile set's tiles by name. Read it before you make or write the part; its file is checked against it when it lands.", "inputSchema": object(json!({"item": named("The item"), "kind": {"type": "string"}, "id": {"type": "string"}, "slot": slot()}), &["slot"])}),
        json!({"name": "check_model", "description": "Run PolyWright's kind design check on a model, {\"kinds\": [...]} with each kind as a proposal writes it: every problem, a line each. As a validator, `submission` is the model designer's whole answer.", "inputSchema": object(json!({
            "model": object(json!({"kinds": {"type": "array", "items": {"type": "object"}}}), &["kinds"]),
            "submission": {"type": "string"}
        }), &[])}),
        json!({"name": "propose_create", "description": "Propose a new item. Possible duplicates are checked when it is placed: say what to do about one with on_duplicate.", "inputSchema": object(proposal(json!({
            "kind": {"type": "string"}, "id": {"type": "string"}, "fields": {"type": "object"},
            "on_duplicate": {"type": "string", "enum": ["ask", "reuse", "variant_of", "derived_from", "related_to", "create_anyway"]}
        })), &["kind"])}),
        json!({"name": "propose_copy", "description": "Propose a copy of an item: into a new item (with a name, an id and files of its own) or onto one there is, of its kind or another. It carries the fields, the parts (each file written again as the target's own) and the links, as far as the target's kind takes them; the answer's `copied` says what went and what was left out, with why. With none of fields, parts and links given everything is carried; with any given, only what they name (\"*\" names all of its sort). `map` gives what a carried thing is called on the target, and `set` writes field values on top. The item copied is only read: this is how what the `copied` input holds is placed.", "inputSchema": object(proposal(json!({
            "from": key(), "onto": key(), "kind": {"type": "string"}, "id": {"type": "string"},
            "fields": names(), "parts": names(), "links": names(),
            "map": object(json!({"fields": renames(), "parts": renames(), "links": renames()}), &[]),
            "set": {"type": "object"}
        })), &["from"])}),
        json!({"name": "propose_set_field", "description": "Propose a new value for one field, by JSON Pointer (/title). A field that sets a value an item's part is held to is the asker's: changing one on an item you did not make is refused.", "inputSchema": object(proposal(json!({"item": key(), "path": {"type": "string"}, "value": {"description": "Any JSON value; the kind's schema for the field checks it."}})), &["item", "path", "value"])}),
        json!({"name": "propose_link", "description": "Propose a link from one item to another.", "inputSchema": object(link(), &["from", "link", "to"])}),
        json!({"name": "propose_unlink", "description": "Propose removing a link.", "inputSchema": object(link(), &["from", "link", "to"])}),
    ]
}

/// The input schema of the tool `name`, when there is one.
pub(super) fn input_schema(name: &str) -> Option<Value> {
    all_specs()
        .into_iter()
        .find(|spec| spec["name"] == name)
        .map(|spec| spec["inputSchema"].clone())
}

#[cfg(test)]
mod tests;
