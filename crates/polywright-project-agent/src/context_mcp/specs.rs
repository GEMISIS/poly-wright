//! The tools' specs as `tools/list` describes them, each input schema
//! closed: every object the tools take, and every object inside one,
//! names the keys it takes (`additionalProperties: false`), so a key a
//! writer guesses is refused with the nearest one it takes
//! ([`super::args::check`]), never read as nothing.
//!
//! The schemas are in the subset `panel_spec::schema` checks, which is
//! also what checks a call against them.

use serde_json::{Value, json};

use super::{
    DOC_TOOL, ITEM_FORMS, JOIN_TOOL, LOOK_TOOL, MAIN_TOOL, NO_PLAN_TOOL, PANEL_TOOLS,
    READ_SPEC_TOOL, READ_TOOLS, REPLACE_TOOL, WRITTEN_TOOL, tool_name,
};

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

/// A region of an item: one of the region shapes, closed.
fn region() -> Value {
    let shape = |name: &str, fields: Value, required: &[&str]| {
        let mut properties = fields;
        properties["shape"] = json!({"const": name});
        let mut all = vec!["shape"];
        all.extend(required);
        object(properties, &all)
    };
    let number = || json!({"type": "number"});
    let whole = || json!({"type": "integer", "minimum": 0});
    let strings = || json!({"type": "array", "items": {"type": "string"}});
    json!({"oneOf": [
        shape("rect", json!({"x": number(), "y": number(), "w": number(), "h": number()}), &["x", "y", "w", "h"]),
        shape("mask", json!({"width": whole(), "height": whole(), "runs": {"type": "array", "items": whole()}}), &["width", "height", "runs"]),
        shape("cell_range", json!({"row0": whole(), "col0": whole(), "row1": whole(), "col1": whole()}), &["row0", "col0", "row1", "col1"]),
        shape("text_range", json!({"start": whole(), "end": whole()}), &["start", "end"]),
        shape("time_range", json!({"start_ms": whole(), "end_ms": whole()}), &["start_ms", "end_ms"]),
        shape("subset", json!({"items": strings()}), &["items"]),
        shape("node_set", json!({"nodes": strings()}), &["nodes"]),
    ]})
}

/// An edit layer, closed: its payload is the layer kind's own.
fn layer() -> Value {
    object(
        json!({
            "id": {"type": "string"},
            "kind": {"enum": ["strokes", "image", "mask", "transform_op"]},
            "payload": {"type": "object", "description": "An image layer's is {base64, x, y, region}."},
            "visible": {"type": "boolean"}
        }),
        &["id", "kind"],
    )
}

/// A kind's definition as `register_type` takes it, closed at every level
/// a kind's file is: its parts' and links' keys too.
pub(super) fn definition() -> Value {
    let strings = json!({"type": "array", "items": {"type": "string"}});
    let part = object(
        json!({
            "name": {"type": "string"},
            "accepts": strings,
            "many": {"type": "boolean"},
            "description": {"type": "string"},
            "purpose": {"type": "string"},
            "contract": {"type": "string", "description": "<id>@<version>, such as tile_sheet@1."},
            "spec": {"type": "object", "description": "The contract's spec values every item shares."}
        }),
        &["name", "accepts"],
    );
    let link = object(
        json!({
            "name": {"type": "string"},
            "kind": {"type": "string"},
            "many": {"type": "boolean"},
            "description": {"type": "string"},
            "where": {"type": "object", "description": "Which of the kind's items it takes: field name to a value, or to a list meaning any one of them (a list field holding any one)."}
        }),
        &["name"],
    );
    object(
        json!({
            "id": {"type": "string"},
            "name": {"type": "string"},
            "description": {"type": "string"},
            "extends": {"type": "string"},
            "fields": {"type": "object", "description": "Its fields, as a JSON Schema. A string with a `pattern` also gives `x-pattern-hint`: what fits it, in a sentence for the person typing, such as \"Use a date like 2026-01-31.\"; a form shows them that, never the pattern, and a pattern without one is refused. A field a row of a list must hold, whose rules a blank value breaks, gives a `default` that fits, or no row can be added."},
            "parts": {"type": "array", "items": part},
            "refs": {"type": "array", "items": link},
            "layout": {"type": "object"},
            "identity": strings,
            "policy": {"enum": ["authored", "derived", "referenced", "locked"]},
            "internal": {"type": "boolean"}
        }),
        &[],
    )
}

/// Whether the tool `name` only reads: it describes, finds, reads or
/// checks, and changes nothing, in the project or on the run's desk. A
/// proposal, a panel write and a look (which draws and spends) do not.
fn reads_only(name: &str) -> bool {
    READ_TOOLS.contains(&name) || [PANEL_TOOLS[0], WRITTEN_TOOL, READ_SPEC_TOOL].contains(&name)
}

/// Whether `tool`, as a stage names it (`items__find_items`), is one of
/// the store's tools that only reads.
pub fn is_read_tool(tool: &str) -> bool {
    let prefix = tool_name("");
    tool.strip_prefix(&prefix).is_some_and(reads_only)
}

/// Whether `tool`, as a stage names it, is one of the store's tools whose
/// call can be taken back or changes nothing (a two-way door): each that
/// only reads ([`is_read_tool`]), and the look, whose only effect is
/// drawing the run's own panel and judging the picture, and each
/// proposal ([`is_proposal_tool`]), which lands with its task and is
/// undone with it. The store's panel writes are not.
pub fn is_two_way_tool(tool: &str) -> bool {
    is_read_tool(tool) || tool == tool_name(LOOK_TOOL) || is_proposal_tool(tool)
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
        json!({"name": "describe_catalog", "description": "The panel components, controller packs and transforms there are, each with what it accepts and its props.", "inputSchema": object(json!({}), &[])}),
        json!({"name": "find_items", "description": "Search the items: by kind, field values, a name like this, or a file's SHA-256. Best first, each with its key and version.", "inputSchema": object(json!({
            "kind": named(KIND_OR_ITEM), "id": {"type": "string"}, "item": named("The item"), "identity": {"type": "object"},
            "name_like": {"type": "string"}, "sha256": {"type": "string"}, "limit": {"type": "integer", "minimum": 1}
        }), &[])}),
        json!({"name": "read_item", "description": "One item whole: its version, fields, files and links. Your proposals about it are held if it changes after you read it.", "inputSchema": object(json!({"item": named("The item"), "kind": {"type": "string"}, "id": {"type": "string"}}), &[])}),
        json!({"name": "read_asset", "description": "An item's file in a slot as it shows now, its working copy's visible layers on top, as a picture; with layers true, the layer stack instead.", "inputSchema": object(json!({"item": key(), "slot": slot(), "layers": {"type": "boolean"}}), &["item", "slot"])}),
        json!({"name": "describe_part", "description": "The contract an item's part holds to, as one JSON object: its spec (what to make, exactly), its file's JSON Schema and, for a tile map, its tile set's tiles by name. Read it before you make or write the part; a file you point the part at is checked against it.", "inputSchema": object(json!({"item": named("The item"), "kind": {"type": "string"}, "id": {"type": "string"}, "slot": slot()}), &["slot"])}),
        json!({"name": "check_made", "description": "Measure a file this run's own media stage made (a made entry, by the name you were shown, stand-in names included, or its sha256; works while the run is still going) and hold it to the contract of an item's part: what the file is (its size, its length) and every problem landing will refuse it for, with how to fix it. What it can't measure (whether a sound loops) it says so of; you judge that by ear. `set_by` says who sets each spec value a problem is held to: the item's own field, or the kind. Neither is this run's to change on an item it did not make, so never offer changing one as an answer to a question: report the shortfall.", "inputSchema": object(json!({"made": {"type": "string", "description": "The made entry: its name, or its sha256."}, "item": key(), "slot": slot()}), &["made", "item", "slot"])}),
        json!({"name": "check_part", "description": "Hold a file this run wrote in its copy of the project (a data part such as a map, a table or a values file, or any part's file) to the contract of an item's part, with the same check a proposal and landing make, against the item as your proposals so far leave it: what the file is, the spec it was held to, whether it holds, what is wrong and every problem, each with how to fix it. Run it on the file before you hand it back or judge it; a file outside the run's copy is refused. `set_by` says who sets each spec value a problem is held to: the item's own field, or the kind. Neither is this run's to change on an item it did not make, so never offer changing one as an answer to a question: report the shortfall.", "inputSchema": object(json!({"path": {"type": "string", "description": "The file you wrote, by its path from the project's top."}, "item": key(), "slot": slot()}), &["path", "item", "slot"])}),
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
        json!({"name": "propose_set_asset", "description": "Propose pointing an item's slot at a file you wrote, by its project path.", "inputSchema": object(proposal(json!({"item": key(), "slot": slot(), "path": {"type": "string"}})), &["item", "slot", "path"])}),
        json!({"name": "propose_link", "description": "Propose a link from one item to another.", "inputSchema": object(link(), &["from", "link", "to"])}),
        json!({"name": "propose_unlink", "description": "Propose removing a link.", "inputSchema": object(link(), &["from", "link", "to"])}),
        json!({"name": "propose_annotate", "description": "Propose a note on an item, optionally about one region of it.", "inputSchema": object(proposal(json!({"item": key(), "note": {"type": "string"}, "region": region()})), &["item", "note"])}),
        json!({"name": "propose_layer", "description": "Propose an edit layer on an item's picture: {id, kind: strokes|image|mask|transform_op, payload}. An image layer's payload is {base64, x, y, region}. The file is untouched until the user saves it.", "inputSchema": object(proposal(json!({"item": key(), "slot": slot(), "layer": layer()})), &["item", "slot", "layer"])}),
        json!({"name": "register_type", "description": "Propose a new kind, or a change to one you may change: its definition as describe_registry shows kinds.", "inputSchema": object(proposal(json!({"kind": {"type": "string"}, "definition": definition()})), &["kind", "definition"])}),
        json!({"name": REPLACE_TOOL, "description": "Hand back the replacement for the selection, the same shape as it: a picture of exactly the selected rectangle ({base64}), the text for the selected characters ({text}), or the rows of the selected cells ({rows}).", "inputSchema": object(json!({
            "base64": {"type": "string"}, "text": {"type": "string"}, "rows": {"type": "array"}, "note": {"type": "string"}
        }), &[])}),
        json!({"name": "check_panel_spec", "description": "Check a panel spec (YAML) against the catalog and the model: every problem, structured.", "inputSchema": object(json!({"spec": {"type": "string"}}), &["spec"])}),
        json!({"name": "write_panel_spec", "description": "Check a panel spec (YAML) and, when it is clean, write it as its panel. Only the panels this run was given.", "inputSchema": object(json!({"spec": {"type": "string"}}), &["spec"])}),
        json!({"name": NO_PLAN_TOOL, "description": "Plan no panel, saying why: the kinds the request needs that the project keeps none of (the model designer adds kinds), or none when the panels it asks for exist already. Then end your turn.", "inputSchema": object(json!({"missing_kinds": {"type": "array", "items": {"type": "string"}, "description": "The ids of the kinds needed and missing, each a short lower-case kind id such as \"level\" or \"tile_set\" and nothing else; empty when there is nothing to add. What each holds (its fields) goes in why."}, "why": {"type": "string", "description": "Why, in a sentence, with what each missing kind holds."}}), &["missing_kinds", "why"])}),
        json!({"name": WRITTEN_TOOL, "description": "Whether a panel writer's answer names a panel this run wrote: {\"ok\"}, or {\"ok\": false, \"reason\"} with what to do. The writer's stage runs it on its answer.", "inputSchema": object(json!({"submission": {"type": "string", "description": "The writer's answer, as JSON text."}}), &["submission"])}),
        json!({"name": LOOK_TOOL, "description": "Have PolyWright draw a panel you wrote, with the project's items and with none, and judge its screenshots: the verdict, with what blocks it and what would only polish it. Once per panel.", "inputSchema": object(json!({"panel": {"type": "string", "description": "The panel's id."}, "brief": {"type": "string", "description": "What the panel is for, from your brief."}}), &["panel", "brief"])}),
        json!({"name": MAIN_TOOL, "description": "Record what each planned panel is for, when the request names one thing it is to show (a diagram, a map, a chart): the catalog component that shows it. Call it once, after the plan's panel ids are settled, with every such panel: each call replaces what was recorded, and an empty list clears it. A panel added without its component is not delivered, whatever else it holds.", "inputSchema": object(json!({"mains": {"type": "array", "items": object(json!({"panel": {"type": "string", "description": "The planned panel's id: one this run may write."}, "component": {"type": "string", "description": "The catalog component that shows it, such as view.diagram."}, "what": {"type": "string", "description": "What it is, in a few words, as the request names it."}, "entry": {"type": "string", "description": "The page of the project it shows, for a component that shows one (view.web): a file the project already has, never one a panel run makes."}}), &["panel", "component", "what"])}}), &["mains"])}),
        json!({"name": READ_SPEC_TOOL, "description": "A panel's spec (YAML) as it is now: as this run last wrote it, else as the project has it. Read it before you change a panel that exists.", "inputSchema": object(json!({"panel": {"type": "string", "description": "The panel's id."}}), &["panel"])}),
        json!({"name": DOC_TOOL, "description": "Write a diagram's document under docs/ in this run's copy of the project, for one panel: a line on what it shows, then a fenced mermaid block (or a .mmd file of Mermaid alone). What view.diagram will draw from it is parsed first: the answer counts its nodes and edges, and one that does not parse, draws nothing, or holds no diagram is refused with the line, column and what would be right, and nothing is written. A file the project has is written over only when this run wrote it for the same panel, or a panel this run may change binds it. It lands with the task when a panel that lands binds it.", "inputSchema": object(json!({"path": {"type": "string", "description": "Where, under docs/, such as docs/overview.md."}, "text": {"type": "string", "description": "The document's whole text."}, "panel": {"type": "string", "description": "The panel it is for: one this run may write."}}), &["path", "text", "panel"])}),
        json!({"name": JOIN_TOOL, "description": "Join the segments this run made of an item's sound or clip (each by its sha256, in order, as context_list lists the segments region) into the part's one file, at the length its spec asks: a sound as one WAV with a short crossfade at each seam, a clip cut to cut. The joined file lands as the part when the run ends. Answers each segment's length and each seam.", "inputSchema": object(json!({"item": key(), "slot": slot(), "segments": {"type": "array", "items": {"type": "string"}, "description": "Each segment's sha256, in the order they play."}}), &["item", "slot", "segments"])}),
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
