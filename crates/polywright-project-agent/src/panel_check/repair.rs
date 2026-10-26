//! Deterministic repairs of a panel document, applied before it is judged.
//!
//! Builders lose turns to slips that have exactly one fix: an id in
//! camelCase, a type left as `*/*`, a pipe that needs the one builtin that
//! converts its types, a script that picks the selected item. Each is
//! mended here, silently but with a note, and only when the fix cannot
//! change what the panel means:
//!
//! - an id that breaks the id rule is lowercased and hyphenated, and every
//!   pipe, `via`, param and trigger that names it follows;
//! - an id used twice that nothing refers to is renumbered (one that is
//!   referred to is left, for the error to name both);
//! - a transform output left as `*/*` takes the one concrete type the port
//!   it feeds accepts (JSON only where a port says it accepts JSON);
//! - a pipe whose types never fit gets the one builtin that converts them,
//!   when there is exactly one and it needs no configuration;
//! - a `selected-*` script that only stands in for the selection builtin
//!   is removed and its pipes go to the builtin, when every port it uses
//!   (in pipes, params and triggers) is one the builtin has, it is fed the
//!   items, and no selection input would get a second source.
//!
//! A repair that is not obvious is not made: the check's error says what to
//! do instead ([`super::explain`]). Meaning is never changed.

use std::collections::{BTreeMap, BTreeSet};

use pipeui_core::builtins::BUILTINS;
use pipeui_core::diag::valid_id;
use pipeui_core::path::is_node_id;
use pipeui_core::{Code, Mime, MimePattern, PortMode, Report};
use serde_json::{Map, Value, json};

/// The sections that hold nodes by id.
const SECTIONS: [&str; 4] = ["sources", "transforms", "commands", "sinks"];

/// The selection builtin's inputs, which a script that stands in for it
/// may have.
const SELECTION_IN: [&str; 3] = ["items", "select", "key"];

/// The selection builtin's outputs, which a script that stands in for it
/// may have.
const SELECTION_OUT: [&str; 8] = [
    "subject", "item", "key", "fields", "part", "target", "rows", "options",
];

/// The repairs that need no report: ids, and scripts that pick an item. The
/// notes say what was done, one line each.
pub(crate) fn structure(document: &mut Value) -> Vec<String> {
    let mut notes = bad_ids(document);
    notes.extend(duplicate_ids(document));
    notes.extend(selected_scripts(document));
    notes
}

/// The repairs `report` calls for: a transform output declared `*/*`, and
/// a pipe that needs a converting builtin. `check` is the format checker,
/// which a repair may ask what a trial of itself would leave. The notes say
/// what was done.
pub(crate) fn types(
    document: &mut Value,
    report: &Report,
    check: &dyn Fn(&Value) -> Report,
) -> Vec<String> {
    let mut notes = open_types(document, report, check);
    for error in report
        .errors
        .iter()
        .filter(|e| e.code == Code::MimeMismatch)
    {
        // A pipe whose modes fail too needs more than a converter.
        let moded = report
            .errors
            .iter()
            .any(|other| other.code == Code::ModeMismatch && other.pointer == error.pointer);
        let found = Mismatch::parse(&error.message).filter(|_| !moded);
        notes.extend(found.and_then(|found| bridge(document, &error.pointer, &found)));
    }
    notes
}

/// The notes as the text a builder is told after its check: done in its
/// file (`in_file`), or only in what the check read of it.
pub(crate) fn told(notes: &[String], in_file: bool) -> String {
    let lines: Vec<String> = notes.iter().map(|note| format!("- {note}")).collect();
    let said = match in_file {
        true => {
            "PolyWright repaired these in your file (already done; check again, don't redo them)"
        }
        false => {
            "PolyWright repaired these while checking (your file is as you left it; the panel lands with them)"
        }
    };
    format!("{said}:\n{}", lines.join("\n"))
}

// ---- ids ----

/// Every node id, once for each use, elements first.
fn ids(document: &Value) -> Vec<String> {
    let mut found = Vec::new();
    elements(&document["ui"], &mut |element| {
        if let Some(id) = element.get("id").and_then(Value::as_str) {
            found.push(id.to_owned());
        }
    });
    for section in SECTIONS {
        let nodes = document.get(section).and_then(Value::as_object);
        found.extend(nodes.into_iter().flatten().map(|(id, _)| id.clone()));
    }
    found
}

/// Visit `element` and its descendants.
fn elements(element: &Value, visit: &mut dyn FnMut(&Map<String, Value>)) {
    if let Value::Object(fields) = element {
        visit(fields);
        for child in fields
            .get("children")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            elements(child, visit);
        }
    }
}

/// Visit `element` (when there is one) and its descendants, to change
/// them.
fn elements_mut(element: Option<&mut Value>, visit: &mut dyn FnMut(&mut Map<String, Value>)) {
    if let Some(Value::Object(fields)) = element {
        visit(fields);
        let children = fields.get_mut("children").and_then(Value::as_array_mut);
        for child in children.into_iter().flatten() {
            elements_mut(Some(child), visit);
        }
    }
}

/// The `node.port` ends in `document` that can name a node: its pipes'
/// ends and vias, its commands' params and triggers.
fn ends_mut(document: &mut Value, visit: &mut dyn FnMut(&mut Value)) {
    let pipes = document.get_mut("pipes").and_then(Value::as_array_mut);
    for pipe in pipes.into_iter().flatten() {
        for key in ["from", "to"] {
            pipe.get_mut(key).into_iter().for_each(&mut *visit);
        }
        let via = pipe.get_mut("via").and_then(Value::as_array_mut);
        via.into_iter().flatten().for_each(&mut *visit);
    }
    let commands = document.get_mut("commands").and_then(Value::as_object_mut);
    for command in commands
        .into_iter()
        .flat_map(|commands| commands.values_mut())
    {
        let params = command.get_mut("params").and_then(Value::as_object_mut);
        for param in params.into_iter().flat_map(|params| params.values_mut()) {
            param.get_mut("from").into_iter().for_each(&mut *visit);
        }
        let triggers = command.get_mut("triggers").and_then(Value::as_array_mut);
        for trigger in triggers.into_iter().flatten() {
            trigger.get_mut("from").into_iter().for_each(&mut *visit);
        }
    }
}

/// The node an end names: all of it for a bare id, the part before the dot
/// for `node.port`.
fn node_of(end: &str) -> &str {
    end.split_once('.').map_or(end, |(node, _)| node)
}

/// Whether anything refers to the node `id`.
fn referred(document: &Value, id: &str) -> bool {
    let mut found = false;
    let mut copy = document.clone();
    ends_mut(&mut copy, &mut |end| {
        found |= end.as_str().is_some_and(|end| node_of(end) == id);
    });
    found
}

/// Every end that names `old` now names `new`.
fn follow(document: &mut Value, old: &str, new: &str) {
    ends_mut(document, &mut |end| {
        let text = end.as_str().filter(|text| node_of(text) == old);
        let rest = text.and_then(|text| text.strip_prefix(old));
        if let Some(rest) = rest {
            *end = Value::String(format!("{new}{rest}"));
        }
    });
}

/// Rename the section node `old` to `new`.
fn rename_section(document: &mut Value, old: &str, new: &str) {
    for section in SECTIONS {
        let Some(nodes) = document.get_mut(section).and_then(Value::as_object_mut) else {
            continue;
        };
        if let Some(node) = nodes.remove(old) {
            nodes.insert(new.to_owned(), node);
        }
    }
}

/// Rename the element or node `old` to `new`, and every pipe, `via`,
/// param and trigger that names it.
pub(crate) fn rename_id(document: &mut Value, old: &str, new: &str) {
    rename_section(document, old, new);
    elements_mut(document.get_mut("ui"), &mut |element| {
        if element.get("id").and_then(Value::as_str) == Some(old) {
            element.insert("id".to_owned(), json!(new));
        }
    });
    follow(document, old, new);
}

/// Make every id that breaks the id rule one that doesn't.
fn bad_ids(document: &mut Value) -> Vec<String> {
    let all = ids(document);
    let taken: BTreeSet<&String> = all.iter().collect();
    let mut renames: BTreeMap<String, String> = BTreeMap::new();
    // An id used twice, or holding a dot (which splits a `node.port`), is
    // left for the error: renaming it could join or split nodes.
    let once = |id: &&String| all.iter().filter(|other| other == id).count() == 1;
    for old in all
        .iter()
        .filter(|id| !is_node_id(id) && !id.contains('.'))
        .filter(once)
    {
        let new = valid_id(old).filter(|new| is_node_id(new) && !taken.contains(new));
        let free = |new: &String| !renames.values().any(|used| used == new);
        if let Some(new) = new.filter(free) {
            renames.insert(old.clone(), new);
        }
    }
    let mut notes = Vec::new();
    for (old, new) in &renames {
        rename_id(document, old, new);
        notes.push(format!(
            "renamed the id `{old}` to `{new}` (ids are lowercase letters, digits, - and _)"
        ));
    }
    notes
}

/// Renumber the ids used twice that nothing refers to.
fn duplicate_ids(document: &mut Value) -> Vec<String> {
    let all = ids(document);
    let mut count: BTreeMap<&String, usize> = BTreeMap::new();
    for id in &all {
        *count.entry(id).or_default() += 1;
    }
    // An id that breaks the rule is not renumbered into another that does.
    let dupes: BTreeSet<String> = count
        .into_iter()
        .filter(|(id, times)| *times > 1 && is_node_id(id) && !referred(document, id))
        .map(|(id, _)| id.clone())
        .collect();
    let mut taken: BTreeSet<String> = all.iter().cloned().collect();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut notes = Vec::new();
    let fresh = |id: &str, taken: &mut BTreeSet<String>| {
        let new = (2..)
            .map(|n| format!("{id}-{n}"))
            .find(|new| !taken.contains(new))
            .unwrap_or_default();
        taken.insert(new.clone());
        new
    };
    elements_mut(document.get_mut("ui"), &mut |element| {
        let Some(id) = element.get("id").and_then(Value::as_str).map(str::to_owned) else {
            return;
        };
        if dupes.contains(&id) && !seen.insert(id.clone()) {
            let new = fresh(&id, &mut taken);
            notes.push(format!(
                "renamed a second use of the id `{id}` to `{new}`; nothing referred to it"
            ));
            element.insert("id".to_owned(), json!(new));
        } else {
            seen.insert(id);
        }
    });
    for section in SECTIONS {
        let keys: Vec<String> = document
            .get(section)
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .map(|(id, _)| id.clone())
            .collect();
        for id in keys {
            if dupes.contains(&id) && !seen.insert(id.clone()) {
                let new = fresh(&id, &mut taken);
                notes.push(format!("renamed the {section} entry `{id}`, a second use of that id, to `{new}`; nothing referred to it"));
                rename_section(document, &id, &new);
            }
        }
    }
    notes
}

// ---- scripts that pick the selected item ----

/// Whether the transform `id` (`node`) is a script written to pick the
/// selected item: `selected` alone or `selected-*`/`selected_*` by id or by
/// file, and declaring no port the selection builtin hasn't.
fn picks_selection(id: &str, node: &Value) -> bool {
    let named = |text: &str| {
        let stem = text.split('.').next().unwrap_or_default();
        stem == "selected" || stem.starts_with("selected-") || stem.starts_with("selected_")
    };
    let src = node.get("src").and_then(Value::as_str);
    let file = src.and_then(|src| src.rsplit('/').next());
    let declared = |key: &str, allowed: &[&str]| {
        let ports = node.get(key).and_then(Value::as_object);
        ports.is_none_or(|ports| ports.keys().all(|port| allowed.contains(&port.as_str())))
    };
    node.get("kind").and_then(Value::as_str) == Some("js")
        && (named(id) || file.is_some_and(named))
        && declared("in", &SELECTION_IN)
        && declared("out", &SELECTION_OUT)
}

/// The ports of `script` that the document uses: into it (pipes), and out
/// of it (pipes, command params and triggers). `None` when it is also a
/// `via`, which no builtin stands in for.
fn ports_used(document: &Value, script: &str) -> Option<(Vec<String>, Vec<String>)> {
    let mut inputs = Vec::new();
    let mut outputs = Vec::new();
    let pipes = document.get("pipes").and_then(Value::as_array);
    for pipe in pipes.into_iter().flatten() {
        let end = |key: &str| pipe[key].as_str().unwrap_or_default();
        let vias = pipe["via"].as_array().into_iter().flatten();
        if vias.filter_map(Value::as_str).any(|hop| hop == script) {
            return None;
        }
        for (key, list) in [("to", &mut inputs), ("from", &mut outputs)] {
            if let Some((node, port)) = end(key).split_once('.')
                && node == script
            {
                list.push(port.to_owned());
            }
        }
    }
    // A command reads a script's output as a param or a trigger.
    let commands = document.get("commands").and_then(Value::as_object);
    for command in commands.into_iter().flat_map(|commands| commands.values()) {
        let params = command.get("params").and_then(Value::as_object);
        let params = params.into_iter().flat_map(|params| params.values());
        let triggers = command.get("triggers").and_then(Value::as_array);
        let triggers = triggers.into_iter().flatten();
        for from in params
            .chain(triggers)
            .filter_map(|node| node["from"].as_str())
        {
            if let Some((node, port)) = from.split_once('.')
                && node == script
            {
                outputs.push(port.to_owned());
            }
        }
    }
    Some((inputs, outputs))
}

/// The ids of the document's selection builtins.
fn selections(document: &Value) -> Vec<String> {
    let nodes = document.get("transforms").and_then(Value::as_object);
    nodes
        .into_iter()
        .flatten()
        .filter(|(_, node)| {
            node.get("kind").and_then(Value::as_str) == Some("builtin")
                && node.get("name").and_then(Value::as_str) == Some("selection")
        })
        .map(|(id, _)| id.clone())
        .collect()
}

/// What feeds the input `port` of `node`: each pipe into it, by where it
/// comes from and what it goes through.
fn feeders(document: &Value, node: &str, port: &str) -> Vec<(Value, Value)> {
    let want = format!("{node}.{port}");
    let pipes = document.get("pipes").and_then(Value::as_array);
    let into = pipes.into_iter().flatten();
    let mut found: Vec<(Value, Value)> = into
        .filter(|pipe| pipe["to"].as_str() == Some(want.as_str()))
        .map(|pipe| (pipe["from"].clone(), pipe["via"].clone()))
        .collect();
    found.dedup();
    found
}

/// Replace each `selected-*` script by the selection builtin when every
/// port it uses is one the builtin has, it is fed the items, and (in a
/// selection the panel has) no input would get a second source.
fn selected_scripts(document: &mut Value) -> Vec<String> {
    let scripts: Vec<String> = document
        .get("transforms")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(id, node)| picks_selection(id, node))
        .map(|(id, _)| id.clone())
        .collect();
    let mut notes = Vec::new();
    for script in scripts {
        let Some((inputs, outputs)) = ports_used(document, &script) else {
            continue;
        };
        let fits = !outputs.is_empty()
            && inputs.iter().any(|port| port == "items")
            && inputs
                .iter()
                .all(|port| SELECTION_IN.contains(&port.as_str()))
            && outputs
                .iter()
                .all(|port| SELECTION_OUT.contains(&port.as_str()));
        let existing = selections(document);
        // Merging into a selection the panel has must not give an input a
        // second source: what feeds it must be what fed the script.
        let crowded = existing.first().is_some_and(|node| {
            inputs.iter().any(|port| {
                let theirs = feeders(document, node, port);
                !theirs.is_empty() && theirs != feeders(document, &script, port)
            })
        });
        if !fits || existing.len() > 1 || crowded {
            continue;
        }
        let (selection, made) = match existing.first() {
            Some(id) => (id.clone(), false),
            None => (unused(document, "selection"), true),
        };
        let transforms = document
            .get_mut("transforms")
            .and_then(Value::as_object_mut);
        transforms.into_iter().for_each(|transforms| {
            transforms.remove(&script);
            if made {
                let node = json!({"kind": "builtin", "name": "selection"});
                transforms.insert(selection.clone(), node);
            }
        });
        follow(document, &script, &selection);
        dedupe_pipes(document);
        let how = if made { "added" } else { "used" };
        notes.push(format!(
            "removed the script `{script}`, which picked the selected item, and piped its ports through the selection builtin `{selection}` ({how} it); its file is unused"
        ));
    }
    notes
}

/// `base`, or `base-2`, ... when the document already has such a node.
fn unused(document: &Value, base: &str) -> String {
    let taken: BTreeSet<String> = ids(document).into_iter().collect();
    std::iter::once(base.to_owned())
        .chain((2..).map(|n| format!("{base}-{n}")))
        .find(|id| !taken.contains(id))
        .unwrap_or_default()
}

/// Drop a pipe that repeats an earlier one.
fn dedupe_pipes(document: &mut Value) {
    let pipes = document.get_mut("pipes").and_then(Value::as_array_mut);
    pipes.into_iter().for_each(|pipes| {
        let mut seen: Vec<Value> = Vec::new();
        pipes.retain(|pipe| {
            let fresh = !seen.contains(pipe);
            seen.push(pipe.clone());
            fresh
        });
    });
}

// ---- types ----

/// A type mismatch, as the check words it: `A.x emits t1 or t2, which B.y
/// doesn't accept; it accepts p1 or p2`.
pub(super) struct Mismatch {
    /// The emitting end, `node.port`.
    pub(super) from: String,
    /// What it emits; none when its declaration is not a concrete type.
    pub(super) produced: Vec<String>,
    /// What the accepting end takes.
    pub(super) accepts: Vec<String>,
}

impl Mismatch {
    /// The mismatch `message` says, when it is worded that way.
    pub(super) fn parse(message: &str) -> Option<Self> {
        let (from, rest) = message.split_once(" emits ")?;
        let (produced, rest) = rest.split_once(", which ")?;
        let (_, accepts) = rest.split_once(" doesn't accept; it accepts ")?;
        let list = |text: &str| -> Vec<String> {
            text.split(" or ")
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(str::to_owned)
                .collect()
        };
        Some(Self {
            from: from.to_owned(),
            produced: list(produced),
            accepts: list(accepts),
        })
    }
}

/// The `transform.port` outputs `report` says are declared `*/*`, which a
/// port can't carry, as the checker points at them.
fn open_outputs(document: &Value, report: &Report) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for error in report.errors.iter().filter(|e| e.code == Code::BadMime) {
        let rest = error.pointer.strip_prefix("/transforms/");
        let parts: Vec<&str> = rest.into_iter().flat_map(|rest| rest.split('/')).collect();
        if let [node, "out", port, ..] = parts[..] {
            let decl = document.pointer(&format!("/transforms/{node}/out/{port}"));
            let open = decl.is_some_and(|decl| {
                decl.as_str() == Some("*/*")
                    || decl.get("mime").and_then(Value::as_str) == Some("*/*")
            });
            if open && !found.contains(&(node.to_owned(), port.to_owned())) {
                found.push((node.to_owned(), port.to_owned()));
            }
        }
    }
    found
}

/// A type no port accepts by accident, to ask what a pipe takes.
const PROBE: &str = "application/x-pipeui-probe";

/// Declare each transform output left as `*/*` as the type the pipe it
/// feeds takes. A trial declares them all a type nothing accepts and asks
/// `check` what each pipe then says it accepts: JSON among them (an
/// explicit JSON port), else the one concrete type. An output whose pipe
/// takes anything, or several types and not JSON, stays as it was.
fn open_types(
    document: &mut Value,
    report: &Report,
    check: &dyn Fn(&Value) -> Report,
) -> Vec<String> {
    let outputs = open_outputs(document, report);
    if outputs.is_empty() {
        return Vec::new();
    }
    let mut trial = document.clone();
    for (node, port) in &outputs {
        set_type(&mut trial, node, port, PROBE);
    }
    let after = check(&trial);
    let mismatches: Vec<Mismatch> = after
        .errors
        .iter()
        .filter(|e| e.code == Code::MimeMismatch)
        .filter_map(|e| Mismatch::parse(&e.message))
        .collect();
    let mut notes = Vec::new();
    for (node, port) in outputs {
        let from = format!("{node}.{port}");
        let mut here = mismatches.iter().filter(|found| found.from == from);
        let wanted = here
            .next()
            .filter(|_| here.next().is_none())
            .and_then(|found| {
                let json = found.accepts.iter().any(|mime| mime == "application/json");
                match json {
                    true => Some("application/json".to_owned()),
                    false => single_concrete(&found.accepts),
                }
            });
        if let Some(mime) = wanted {
            set_type(document, &node, &port, &mime);
            notes.push(format!(
                "declared the output `{from}` as `{mime}`, the type its pipe takes, in place of `*/*`"
            ));
        }
    }
    notes
}

/// The one concrete type among `accepts`, when there is exactly one.
fn single_concrete(accepts: &[String]) -> Option<String> {
    let concrete: Vec<&String> = accepts.iter().filter(|mime| !mime.contains('*')).collect();
    match concrete[..] {
        [only] => Some(only.clone()),
        _ => None,
    }
}

/// Declare the output `port` of the transform `node` as `mime`.
fn set_type(document: &mut Value, node: &str, port: &str, mime: &str) {
    let decl = document.pointer_mut(&format!("/transforms/{node}/out/{port}"));
    decl.into_iter().for_each(|decl| match decl {
        Value::Object(fields) => {
            fields.insert("mime".to_owned(), json!(mime));
        }
        other => *other = json!(mime),
    });
}

/// The builtins that need no configuration, so inserting one is not a
/// guess about what the panel wants.
const BRIDGES: [&str; 3] = ["to-series", "mermaid-to-graph", "to-open"];

/// The builtins that turn one of `produced` into one of `accepts`, among
/// those worth inserting unasked: configuration-free, one value in and one
/// out.
fn converters(produced: &[Mime], accepts: &[MimePattern]) -> Vec<&'static str> {
    BUILTINS
        .iter()
        .filter(|builtin| BRIDGES.contains(&builtin.name))
        .filter(|builtin| builtin.inputs.len() == 1 && builtin.outputs.len() == 1)
        .filter(|builtin| {
            builtin
                .inputs
                .iter()
                .all(|(_, _, mode, _)| *mode == PortMode::Value)
        })
        .filter(|builtin| {
            let takes = builtin.input_decls().into_values().any(|decl| {
                produced
                    .iter()
                    .any(|mime| MimePattern::Exact(decl.mime.clone()).matches(mime))
            });
            let gives = builtin
                .output_decls()
                .into_values()
                .any(|decl| pipeui_core::mime::matches(accepts, &decl.mime));
            takes && gives
        })
        .map(|builtin| builtin.name)
        .collect()
}

/// Put the one builtin that converts what a pipe emits into what it accepts
/// in its `via`, at the hop that failed.
fn bridge(document: &mut Value, pointer: &str, found: &Mismatch) -> Option<String> {
    let rest = pointer.strip_prefix("/pipes/")?;
    let index: usize = rest.split('/').next().unwrap_or_default().parse().ok()?;
    let produced: Vec<Mime> = found
        .produced
        .iter()
        .filter_map(|m| Mime::parse(m).ok())
        .collect();
    let accepts: Vec<MimePattern> = found
        .accepts
        .iter()
        .filter_map(|m| MimePattern::parse(m).ok())
        .collect();
    let [name] = converters(&produced, &accepts)[..] else {
        return None;
    };
    let emitter = node_of(&found.from);
    let pipe = document.pointer(&format!("/pipes/{index}"))?;
    let via: Vec<String> = pipe["via"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|hop| hop.as_str().map(str::to_owned))
        .collect();
    let at = via
        .iter()
        .position(|hop| hop == emitter)
        .map_or(0, |k| k + 1);
    let id = bridge_id(document, name);
    let transforms = document["transforms"].as_object_mut();
    match transforms {
        Some(transforms) => {
            transforms
                .entry(id.clone())
                .or_insert_with(|| json!({"kind": "builtin", "name": name}));
        }
        None => document["transforms"] = json!({id.clone(): {"kind": "builtin", "name": name}}),
    }
    let mut via = via;
    via.insert(at, id.clone());
    document["pipes"][index]["via"] = json!(via);
    Some(format!(
        "added the `{name}` builtin as `{id}` to the pipe from `{}`, to turn {} into {}",
        found.from,
        found.produced.join(" or "),
        found.accepts.join(" or ")
    ))
}

/// The id a bridging `name` builtin goes by: the one already there, else a
/// new one.
fn bridge_id(document: &Value, name: &str) -> String {
    let base = format!("bridge-{name}");
    let node = document.pointer(&format!("/transforms/{base}"));
    let same = node.is_some_and(|node| node.get("name").and_then(Value::as_str) == Some(name));
    if same || node.is_none() {
        return base;
    }
    unused(document, &base)
}

/// `document` with the repairs that need no judgment made, and the notes
/// on what was done: the ones [`structure`] makes, then the ones the
/// checker's report on that calls for. It is the document as a builder's
/// file will hold it, so nothing else (a failing test of its own, say) is
/// changed.
pub(crate) fn repaired(
    validate: &crate::PanelValidator,
    mut document: Value,
    assets: &dyn pipeui_core::host::AssetReader,
) -> (Value, Vec<String>) {
    let mut notes = structure(&mut document);
    let report = validate(&document, assets);
    notes.extend(types(&mut document, &report, &|doc| validate(doc, assets)));
    (document, notes)
}
