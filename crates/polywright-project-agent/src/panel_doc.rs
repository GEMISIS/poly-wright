//! A panel document edited by id: the operations behind the panel
//! builders' structured tools ([`crate::panel_tools`]), on the document as
//! JSON, and the compact outline they answer with instead of the file.
//!
//! A panel's elements (in `ui`), sources, transforms, commands and sinks
//! share one namespace of ids, and pipes join them by `node.port`, so
//! every edit names what it changes by id, never by its place in an
//! array: adding a node, removing one (with every pipe that touches it),
//! connecting and disconnecting two ports, and setting a node's props.
//! Schemas, named in `schemas`, are added and removed the same way.
//! Each operation changes only the document it is given and says what it
//! did, or why it can't, with nothing changed.
//!
//! An element with no id is named by its JSON Pointer instead, as the
//! check's errors name it (`/ui`, `/ui/children/0`): a recipe's tabs and
//! scrolls have none, and a builder that could not name them once left two
//! tabs empty. A tab comes and goes with its label: removing a tab's
//! element removes its label, and adding one labels it, so the labels
//! never stop matching the tabs.

use pipeui_core::PortRef;
use pipeui_core::catalog::shape::COMMAND;
use pipeui_core::path::is_node_id;
use serde_json::{Map, Value, json};

/// The maps of a panel's nodes, by the role a tool names them by.
pub(crate) const ROLES: [(&str, &str); 5] = [
    ("source", "sources"),
    ("transform", "transforms"),
    ("command", "commands"),
    ("sink", "sinks"),
    ("schema", "schemas"),
];

/// The nodes' maps, which pipes can join (not `schemas`).
const NODE_MAPS: [&str; 4] = ["sources", "transforms", "commands", "sinks"];

/// Where a node of a panel is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Place {
    /// An element, at its JSON Pointer under `/ui`.
    Element(String),
    /// A source, transform, command, sink or schema, by its map.
    Node(&'static str),
}

/// A new panel `id`, titled `title`: a root column and nothing else.
pub(crate) fn blank(id: &str, title: &str) -> Value {
    json!({
        "pipeui": 1,
        "id": id,
        "title": title,
        "ui": {"kind": "column", "gap": 12, "children": []}
    })
}

/// Where the element or node `id` is in `doc`; a schema only when
/// `schemas` is asked for.
pub(crate) fn find(doc: &Value, id: &str, schemas: bool) -> Option<Place> {
    if let Some(at) = locate(&doc["ui"], id) {
        return Some(Place::Element(at));
    }
    let maps = NODE_MAPS.iter().chain(schemas.then_some(&"schemas"));
    maps.copied()
        .find(|map| doc[*map].get(id).is_some())
        .map(Place::Node)
}

/// The pointer of the element `id` under `ui` (itself at `/ui`): by its
/// id, or, for one with none, by its JSON Pointer (`/ui/children/0`).
fn locate(ui: &Value, id: &str) -> Option<String> {
    match id.strip_prefix("/ui") {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => ui
            .pointer(rest)
            .filter(|element| element["kind"].is_string())
            .map(|_| id.to_string()),
        _ => element_at(ui, "/ui", id),
    }
}

/// The pointer of the element `id` under `ui` (itself at `at`).
fn element_at(ui: &Value, at: &str, id: &str) -> Option<String> {
    if ui["id"] == id {
        return Some(at.to_string());
    }
    let children = ui["children"].as_array().into_iter().flatten();
    children
        .enumerate()
        .find_map(|(index, child)| element_at(child, &format!("{at}/children/{index}"), id))
}

/// Every element id under `ui`, itself first, depth first.
pub(crate) fn element_ids(ui: &Value) -> Vec<String> {
    let mut ids: Vec<String> = ui["id"].as_str().map(str::to_string).into_iter().collect();
    for child in ui["children"].as_array().into_iter().flatten() {
        ids.extend(element_ids(child));
    }
    ids
}

/// Every id the panel `doc` uses: its elements' and its nodes'.
pub(crate) fn all_ids(doc: &Value) -> Vec<String> {
    let mut ids = element_ids(&doc["ui"]);
    for map in NODE_MAPS {
        let keys = doc[map].as_object().into_iter().flat_map(Map::keys);
        ids.extend(keys.cloned());
    }
    ids
}

/// The map a tool's `role` names, or why there is none.
pub(crate) fn role_map(role: &str) -> Result<&'static str, String> {
    ROLES
        .iter()
        .find(|(name, _)| *name == role)
        .map(|(_, map)| *map)
        .ok_or_else(|| {
            format!("there is no role {role:?}: it is element, source, transform, command, sink or schema")
        })
}

/// What a tool adds: an element under `parent` (the root when `None`) at
/// `index` (the end when `None`), or a node of `role`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Addition<'a> {
    /// `element`, or a role of [`ROLES`].
    pub(crate) role: &'a str,
    /// Its id.
    pub(crate) id: &'a str,
    /// What it is: its `kind` and props (an element's children too).
    pub(crate) node: Value,
    /// An element's parent, by id.
    pub(crate) parent: Option<&'a str>,
    /// Where among its parent's children.
    pub(crate) index: Option<usize>,
}

/// Add `addition` to `doc`.
pub(crate) fn add(doc: &mut Value, addition: Addition<'_>) -> Result<String, String> {
    let Addition {
        role,
        id,
        mut node,
        parent,
        index,
    } = addition;
    if !node.is_object() {
        return Err(format!("{id}: the node is a JSON object"));
    }
    if role == "schema" {
        return add_schema(doc, id, node);
    }
    if !is_node_id(id) {
        return Err(format!(
            "{id:?} is not an id: 1-64 lowercase letters, digits, \"-\" and \"_\", starting with a letter"
        ));
    }
    let mut note = String::new();
    if role == "command" {
        let dropped = node
            .as_object_mut()
            .and_then(|fields| fields.remove("kind"));
        if dropped.is_some() {
            note = " (dropped kind: commands have none)".to_string();
        }
        command_fields(id, &node)?;
    } else if !node["kind"].is_string() {
        return Err(format!("{id}: the node names its \"kind\""));
    }
    node["id"] = json!(id);
    let mut taken = all_ids(doc);
    if role == "element" {
        let new = element_ids(&node);
        if let Some(clash) = new.iter().find(|new| taken.contains(new)) {
            return Err(format!(
                "the panel has an element or node {clash} already: pick another id"
            ));
        }
        if let Some(bad) = new.iter().find(|new| !is_node_id(new)) {
            return Err(format!(
                "{bad:?} is not an id: lowercase letters, digits, \"-\" and \"_\""
            ));
        }
        taken.extend(new);
        let at = match parent {
            None => "/ui".to_string(),
            Some(parent) => locate(&doc["ui"], parent)
                .ok_or_else(|| format!("there is no element {parent} to add {id} under"))?,
        };
        let label = tab_label(&node, id);
        let Some(parent_element) = doc.pointer_mut(&at).and_then(Value::as_object_mut) else {
            return Err(format!(
                "{} has no children to add {id} to",
                parent.unwrap_or("the root")
            ));
        };
        let tabs = parent_element.get("kind") == Some(&json!("tabs"));
        let Some(children) = parent_element
            .entry("children")
            .or_insert(json!([]))
            .as_array_mut()
        else {
            return Err(format!(
                "{} has no children to add {id} to",
                parent.unwrap_or("the root")
            ));
        };
        let count = children.len();
        let index = index.unwrap_or(count).min(count);
        children.insert(index, node);
        let labels = parent_element
            .get_mut("labels")
            .and_then(Value::as_array_mut)
            .filter(|labels| tabs && labels.len() == count);
        let Some(labels) = labels else {
            return Ok(format!("added the element {id}"));
        };
        labels.insert(index, json!(label));
        return Ok(format!(
            "added the element {id}, as the tab {label:?} (patch the tabs' labels to rename it)"
        ));
    }
    let map = role_map(role)?;
    if taken.iter().any(|known| known == id) {
        return Err(format!(
            "the panel has an element or node {id} already: pick another id"
        ));
    }
    node.as_object_mut().into_iter().for_each(|fields| {
        fields.remove("id");
    });
    entry_map(doc, map)?.insert(id.to_string(), node);
    Ok(format!("added the {role} {id}{note}"))
}

/// A command's required fields that `node` lacks, with their docs and a
/// minimal example, as an error; `Ok` when it has them all.
fn command_fields(id: &str, node: &Value) -> Result<(), String> {
    let missing: Vec<String> = COMMAND
        .iter()
        .filter(|field| field.required && node.get(field.name).is_none())
        .map(|field| format!("- {}: {}", field.name, field.doc))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{id}: the command lacks required fields:\n{}\nA command has no \"kind\"; for example {}",
        missing.join("\n"),
        r#"{"title":"Run","argv":["npm","start"],"category":"run"}"#
    ))
}

/// Add the schema `name` to `doc`.
fn add_schema(doc: &mut Value, name: &str, schema: Value) -> Result<String, String> {
    if !is_node_id(name) {
        return Err(format!(
            "{name:?} is not a schema name: lowercase letters, digits, \"-\" and \"_\""
        ));
    }
    let schemas = entry_map(doc, "schemas")?;
    if schemas.contains_key(name) {
        return Err(format!(
            "the panel has a schema {name} already: patch it, or pick another name"
        ));
    }
    schemas.insert(name.to_string(), schema);
    Ok(format!("added the schema {name}"))
}

/// The map `name` of `doc`, made when it has none.
fn entry_map<'a>(doc: &'a mut Value, name: &str) -> Result<&'a mut Map<String, Value>, String> {
    let slot = doc
        .as_object_mut()
        .map(|fields| fields.entry(name).or_insert(json!({})));
    slot.and_then(Value::as_object_mut)
        .ok_or_else(|| format!("the panel's {name} are not a JSON object: fix the file first"))
}

/// A tab's label for the element `node`, added as `id`: its title, else
/// its id in words (`brand-assets` is "Brand assets").
fn tab_label(node: &Value, id: &str) -> String {
    if let Some(title) = node["title"]
        .as_str()
        .filter(|title| !title.trim().is_empty())
    {
        return title.trim().to_string();
    }
    let words = id.replace(['-', '_'], " ");
    let mut chars = words.trim().chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => id.to_string(),
    }
}

/// Remove the element, node or schema `id` from `doc`, with every pipe
/// that touches what goes (an element's descendants too); a tab goes with
/// its label.
pub(crate) fn remove(doc: &mut Value, id: &str) -> Result<String, String> {
    let label = tab_of(doc, id).and_then(|(labels, index)| {
        let labels = doc.pointer_mut(&labels).and_then(Value::as_array_mut)?;
        Some(labels.remove(index))
    });
    let said = take_out(doc, id)?;
    Ok(match label.as_ref().and_then(Value::as_str) {
        Some(label) => format!("{said}, with its tab label {label:?}"),
        None => said,
    })
}

/// Where the label of the tab `id` is in `doc`, when `id` is an element
/// whose parent is a tabs with one label per child: the labels' pointer
/// and its index among them.
fn tab_of(doc: &Value, id: &str) -> Option<(String, usize)> {
    let Some(Place::Element(at)) = find(doc, id, false) else {
        return None;
    };
    let (children, index) = at.rsplit_once('/')?;
    let index: usize = index.parse().ok()?;
    let parent = children.strip_suffix("/children")?;
    let element = doc.pointer(parent)?;
    let labels = element["labels"].as_array()?;
    let count = element["children"].as_array()?.len();
    (element["kind"] == "tabs" && labels.len() == count)
        .then(|| (format!("{parent}/labels"), index))
}

/// Remove the element, node or schema `id` from `doc`, with every pipe
/// that touches what goes, its tab label (if any) left as it is.
fn take_out(doc: &mut Value, id: &str) -> Result<String, String> {
    let gone = match find(doc, id, true) {
        None => return Err(format!("there is no element, node or schema {id}")),
        Some(Place::Element(at)) if at == "/ui" => {
            return Err("the root element stays: change its children instead".to_string());
        }
        Some(Place::Element(at)) => {
            let (parent, index) = at.rsplit_once('/').unwrap_or_default();
            let index: usize = index.parse().unwrap_or_default();
            let children = doc.pointer_mut(parent).and_then(Value::as_array_mut);
            let removed = children.map(|children| children.remove(index));
            element_ids(&removed.unwrap_or_default())
        }
        Some(Place::Node(map)) => {
            let nodes = doc.get_mut(map).and_then(Value::as_object_mut);
            nodes.into_iter().for_each(|nodes| {
                nodes.remove(id);
            });
            vec![id.to_string()]
        }
    };
    let pipes = drop_pipes(doc, &|pipe| {
        let ends = [&pipe["from"], &pipe["to"]].map(|end| end_node(end).to_string());
        let via = pipe["via"].as_array().into_iter().flatten();
        let mut used = ends
            .into_iter()
            .chain(via.filter_map(Value::as_str).map(str::to_string));
        used.any(|node| gone.contains(&node))
    });
    Ok(match pipes {
        0 => format!("removed {id}"),
        1 => format!("removed {id} and the pipe that touched it"),
        many => format!("removed {id} and the {many} pipes that touched it"),
    })
}

/// Take the element `old` out of `doc`, with what it holds and every pipe
/// that touches it, and leave in its place an empty column named `new`,
/// for a part to fill ([`crate::panel_recipe::merge`]): a block that
/// replaces a badge a builder wired by hand goes where the badge was.
pub(crate) fn clear_for(doc: &mut Value, old: &str, new: &str) -> Result<String, String> {
    let Some(Place::Element(at)) = find(doc, old, false) else {
        return Err(format!(
            "{old} is no element of the panel: replace names the element the block takes the place of"
        ));
    };
    // Its place is filled again, so a tab keeps its label.
    let said = take_out(doc, old)?;
    if find(doc, new, true).is_some() {
        return Err(format!("the panel has an element or node {new} already"));
    }
    // `remove` refused the root and took the element out of its parent's
    // children, which are still there.
    let (parent, index) = at.rsplit_once('/').unwrap_or_default();
    let index: usize = index.parse().unwrap_or_default();
    let slot = json!({"kind": "column", "id": new, "children": []});
    let children = doc.pointer_mut(parent).and_then(Value::as_array_mut);
    children
        .into_iter()
        .for_each(|children| children.insert(index, slot.clone()));
    Ok(said)
}

/// The node a pipe end `node.port` names.
fn end_node(end: &Value) -> &str {
    let end = end.as_str().unwrap_or_default();
    end.split_once('.').map_or(end, |(node, _)| node)
}

/// Drop every pipe of `doc` that `gone` says goes; how many went.
fn drop_pipes(doc: &mut Value, gone: &dyn Fn(&Value) -> bool) -> usize {
    let Some(pipes) = doc.get_mut("pipes").and_then(Value::as_array_mut) else {
        return 0;
    };
    let before = pipes.len();
    pipes.retain(|pipe| !gone(pipe));
    before - pipes.len()
}

/// A pipe a tool adds: `from` to `to`, with its options (`via`,
/// `collect`, `debounce_ms`, `min_interval_ms`).
pub(crate) fn connect(
    doc: &mut Value,
    from: &str,
    to: &str,
    options: &Map<String, Value>,
) -> Result<String, String> {
    let ends = [PortRef::parse(from)?, PortRef::parse(to)?];
    for end in &ends {
        if find(doc, &end.node, false).is_none() {
            return Err(format!(
                "there is no element or node {} for {end}",
                end.node
            ));
        }
    }
    let via = options
        .get("via")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    for transform in via {
        let named = transform.as_str().unwrap_or_default();
        if doc["transforms"].get(named).is_none() {
            return Err(format!("there is no transform {transform} to pipe through"));
        }
    }
    let same = |pipe: &Value| pipe["from"] == from && pipe["to"] == to;
    if doc["pipes"].as_array().into_iter().flatten().any(same) {
        return Err(format!("{from} is piped to {to} already"));
    }
    let mut pipe = json!({"from": from, "to": to});
    for key in ["via", "collect", "debounce_ms", "min_interval_ms"] {
        if let Some(value) = options.get(key) {
            pipe[key] = value.clone();
        }
    }
    let pipes = doc
        .as_object_mut()
        .map(|fields| fields.entry("pipes").or_insert(json!([])));
    match pipes.and_then(Value::as_array_mut) {
        Some(pipes) => pipes.push(pipe),
        None => return Err("the panel's pipes are not a list".to_string()),
    }
    Ok(format!("piped {from} to {to}"))
}

/// Remove the pipe from `from` to `to` in `doc`.
pub(crate) fn disconnect(doc: &mut Value, from: &str, to: &str) -> Result<String, String> {
    match drop_pipes(doc, &|pipe| pipe["from"] == from && pipe["to"] == to) {
        0 => Err(format!("{from} is not piped to {to}")),
        _ => Ok(format!("unpiped {from} from {to}")),
    }
}

/// Set `set`'s props on the element, node or schema `id` in `doc`: each
/// key a prop, or a path into one (`config/slot`); null removes it. An
/// element's id and children, and a node's id, stay.
pub(crate) fn patch(doc: &mut Value, id: &str, set: &Map<String, Value>) -> Result<String, String> {
    let at = match find(doc, id, true) {
        None => return Err(format!("there is no element, node or schema {id}")),
        Some(Place::Element(at)) => at,
        Some(Place::Node(map)) => format!("/{map}/{}", pipeui_core::pointer::escape(id)),
    };
    if let Some(fixed) = set
        .keys()
        .find(|key| ["id", "children"].contains(&key.as_str()))
    {
        return Err(format!(
            "{id}'s {fixed} stays: add or remove nodes to change what it holds, or add one with another id"
        ));
    }
    // `find` said where it is, so it is there.
    let mut spare = Value::Null;
    let target = doc.pointer_mut(&at).unwrap_or(&mut spare);
    for (key, value) in set {
        set_path(target, key, value.clone())?;
    }
    let keys: Vec<&str> = set.keys().map(String::as_str).collect();
    Ok(format!("set {} on {id}", keys.join(", ")))
}

/// Set the value at `path` (`a/b`) in `target`, making objects on the
/// way; null removes it.
fn set_path(target: &mut Value, path: &str, value: Value) -> Result<(), String> {
    let mut parts: Vec<&str> = path.split('/').collect();
    let last = parts.pop().unwrap_or_default();
    let mut here = target;
    for part in parts {
        let fields = here
            .as_object_mut()
            .ok_or_else(|| format!("{path}: {part} is inside something that is not an object"))?;
        here = fields.entry(part).or_insert(json!({}));
    }
    let fields = here
        .as_object_mut()
        .ok_or_else(|| format!("{path}: it is inside something that is not an object"))?;
    match value {
        Value::Null => fields.remove(last),
        value => fields.insert(last.to_string(), value),
    };
    Ok(())
}

/// The panel `doc` in brief, one line per element and node, each with
/// the pipes that leave it: what a builder reads instead of the file.
/// Only what `shown` keeps (by id) is listed; an element it drops still
/// shows when one under it is kept.
pub(crate) fn outline(doc: &Value, shown: &dyn Fn(&str) -> bool) -> String {
    let pipes: Vec<&Value> = doc["pipes"].as_array().into_iter().flatten().collect();
    let leaving = |id: &str| -> String {
        let to: Vec<String> = pipes
            .iter()
            .filter(|pipe| end_node(&pipe["from"]) == id)
            .map(|pipe| {
                let port = pipe["from"].as_str().unwrap_or_default();
                let port = port.split_once('.').map_or("", |(_, port)| port);
                let via = pipe["via"].as_array().into_iter().flatten();
                let via: Vec<&str> = via.filter_map(Value::as_str).collect();
                let via = match via.is_empty() {
                    true => String::new(),
                    false => format!(" via {}", via.join(", ")),
                };
                format!("{port} -> {}{via}", pipe["to"].as_str().unwrap_or_default())
            })
            .collect();
        match to.is_empty() {
            true => String::new(),
            false => format!("  [{}]", to.join("; ")),
        }
    };
    let mut lines = vec![format!(
        "panel {} {}",
        doc["id"].as_str().unwrap_or_default(),
        doc["title"]
    )];
    let mut ui = Vec::new();
    element_lines(&doc["ui"], 1, shown, &leaving, &mut ui);
    lines.push("ui:".to_string());
    lines.extend(ui);
    for (role, map) in ROLES {
        let nodes = doc[map].as_object().into_iter().flatten();
        for (id, node) in nodes.filter(|(id, _)| shown(id)) {
            let summary = match role {
                "schema" => String::new(),
                _ => format!(" {}", node_summary(node)),
            };
            lines.push(format!("{role} {id}:{summary}{}", leaving(id)));
        }
    }
    lines.join("\n")
}

/// The lines of the element `ui` and those under it at `depth`, into
/// `lines`; whether any was kept.
fn element_lines(
    ui: &Value,
    depth: usize,
    shown: &dyn Fn(&str) -> bool,
    leaving: &dyn Fn(&str) -> String,
    lines: &mut Vec<String>,
) -> bool {
    let id = ui["id"].as_str().unwrap_or_default();
    let mut below = Vec::new();
    let children = ui["children"].as_array().into_iter().flatten();
    let mut kept = false;
    for child in children {
        kept |= element_lines(child, depth + 1, shown, leaving, &mut below);
    }
    let own = !id.is_empty() && shown(id);
    if !(own || kept || shown("")) {
        return false;
    }
    let kind = ui["kind"].as_str().unwrap_or("?");
    let said = ["text", "label", "title"]
        .iter()
        .find_map(|key| ui[*key].as_str())
        .map(|said| format!(" {:?}", clip(said)))
        .unwrap_or_default();
    let name = match id {
        "" => kind.to_string(),
        id => format!("{kind} {id}"),
    };
    lines.push(format!("{}{name}{said}{}", "  ".repeat(depth), leaving(id)));
    lines.extend(below);
    true
}

/// A node's kind and what tells it apart, in a few words.
fn node_summary(node: &Value) -> String {
    let kind = node["kind"].as_str().unwrap_or("?");
    let named = ["name", "of", "agent", "path", "key", "src", "slot"]
        .iter()
        .filter_map(|key| node[*key].as_str().map(|value| format!("{key}={value}")))
        .collect::<Vec<_>>();
    match named.is_empty() {
        true => kind.to_string(),
        false => format!("{kind} {}", named.join(" ")),
    }
}

/// `text` cut to a few words.
fn clip(text: &str) -> String {
    match text.char_indices().nth(40) {
        Some((end, _)) => format!("{}...", text.get(..end).unwrap_or(text)),
        None => text.to_string(),
    }
}

/// What a JSON Pointer into a panel names: in words a builder acts on, and
/// the ids it is on (a pipe's ends and the transforms it runs through, an
/// element's or node's own), to tell whose it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Subject {
    /// A pipe by its ends, an element or node by its id.
    pub(crate) name: String,
    /// The ids it is on; none for the panel itself.
    pub(crate) ids: Vec<String>,
}

/// What the JSON Pointer `pointer` in `doc` names ([`Subject`]).
pub(crate) fn subject_of(doc: &Value, pointer: &str) -> Subject {
    let one = |id: &str| Subject {
        name: id.to_string(),
        ids: vec![id.to_string()],
    };
    if let Some(rest) = pointer.strip_prefix("/pipes/") {
        let index = rest.split('/').next().unwrap_or_default();
        let pipe = index
            .parse::<usize>()
            .ok()
            .and_then(|index| doc["pipes"].get(index));
        let Some(pipe) = pipe else {
            return Subject {
                name: "a pipe".to_string(),
                ids: Vec::new(),
            };
        };
        let (from, to) = (&pipe["from"], &pipe["to"]);
        let via = pipe["via"].as_array().into_iter().flatten();
        let mut ids = vec![end_node(from).to_string(), end_node(to).to_string()];
        ids.extend(via.filter_map(Value::as_str).map(str::to_string));
        return Subject {
            name: format!(
                "the pipe {} -> {}",
                from.as_str().unwrap_or("?"),
                to.as_str().unwrap_or("?")
            ),
            ids,
        };
    }
    if let Some(rest) = pointer.strip_prefix("/ui") {
        // The elements on the way, outermost first: /ui, /ui/children/0, ...
        let mut elements = vec!["/ui".to_string()];
        let mut tokens = rest.split('/').skip(1);
        while let (Some("children"), Some(index)) = (tokens.next(), tokens.next()) {
            let last = elements.last().cloned().unwrap_or_default();
            elements.push(format!("{last}/children/{index}"));
        }
        let named = elements
            .iter()
            .rev()
            .find_map(|at| doc.pointer(at)?["id"].as_str());
        return named.map_or(
            Subject {
                name: "the root element".to_string(),
                ids: Vec::new(),
            },
            one,
        );
    }
    let mut parts = pointer.trim_start_matches('/').splitn(3, '/');
    let map = parts.next().unwrap_or_default();
    match (ROLES.iter().find(|(_, name)| *name == map), parts.next()) {
        (Some(_), Some(id)) => one(&id.replace("~1", "/").replace("~0", "~")),
        _ => Subject {
            name: "the panel".to_string(),
            ids: Vec::new(),
        },
    }
}

/// What the JSON Pointer `pointer` in `doc` names, in words a builder
/// acts on: a pipe by its ends, an element or node by its id.
pub(crate) fn name_of(doc: &Value, pointer: &str) -> String {
    subject_of(doc, pointer).name
}

#[cfg(test)]
mod tests;
