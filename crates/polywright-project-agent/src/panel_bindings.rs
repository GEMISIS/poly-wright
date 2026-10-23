//! A panel that edits the project's items binds each editor to the item it
//! edits, so one item's edits can never show on, or save into, another.
//!
//! The selection builtin keeps which item is open, by key; an editor takes
//! it as its `subject`, keeps its edits per item, and its saves name that
//! item. What a panel must not do instead ([`binding_problems`]):
//!
//! - an editor whose saves reach an item sink with no `subject` piped to
//!   it;
//! - an item sink fed by an editor that names its item some other way than
//!   that editor's subject: an `item_part` whose `target` doesn't come from
//!   the editor's selection, or an `item_update` or `item_delete` fed
//!   through a script, with no `subject` from that selection;
//! - a table's pick sent to a script that also reads the items, so it
//!   picks an item by its row's place, when the table's rows carry no
//!   `$key` and what the script picks is edited, saved or remade.

use std::collections::{BTreeMap, BTreeSet};

use pipeui_core::{Code, Diagnostic};
use serde_json::Value;

/// The elements that edit what they are given.
pub(crate) const EDITORS: [&str; 5] = ["form", "raster", "tile_grid", "lanes", "animation"];

/// The sinks that change an item.
pub(crate) const ITEM_WRITES: [&str; 3] = ["item_update", "item_part", "item_delete"];

/// What every problem's hint says to do.
pub(crate) const USE_SELECTION: &str = "Keep the open item with the selection builtin: \
    {\"kind\": \"builtin\", \"name\": \"selection\"} with the items source piped to its items and \
    the table's select to its select (the table's value from its rows); pipe its subject to each \
    editor's subject, a form's submit straight to item_update's update, and its target to \
    item_part's target. Write no script that picks an item.";

/// One pipe: where it comes from and goes, by node and port, the
/// transforms it passes through, and where it is in the document.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pipe {
    /// The emitting node and port.
    from: (String, String),
    /// The accepting node and port.
    to: (String, String),
    /// The transforms between, in order.
    via: Vec<String>,
    /// Its JSON Pointer.
    at: String,
}

/// A panel document as its bindings read it.
struct Panel {
    /// Each element node's kind and pointer, by id.
    elements: BTreeMap<String, (String, String)>,
    /// Each source's and sink's kind, by id.
    hosts: BTreeMap<String, String>,
    /// Each transform's builtin name, when it is one; `None` for a script.
    transforms: BTreeMap<String, Option<String>>,
    /// The pipes.
    pipes: Vec<Pipe>,
    /// The transforms whose rows are keyed: the selection builtin, and the
    /// scripts whose own tests show a row's `$key`.
    keyed: BTreeSet<String>,
}

/// `node.port` as a pipe end.
fn end(text: &str) -> (String, String) {
    match text.split_once('.') {
        Some((node, port)) => (node.to_owned(), port.to_owned()),
        None => (text.to_owned(), String::new()),
    }
}

impl Panel {
    /// Read `document`.
    fn read(document: &Value) -> Self {
        let mut elements = BTreeMap::new();
        walk(&document["ui"], "/ui", &mut elements);
        let mut hosts = BTreeMap::new();
        for section in ["sources", "sinks"] {
            let nodes = document.get(section).and_then(Value::as_object);
            for (id, node) in nodes.into_iter().flatten() {
                let kind = node.get("kind").and_then(Value::as_str).unwrap_or_default();
                hosts.insert(id.clone(), kind.to_owned());
            }
        }
        let nodes = document.get("transforms").and_then(Value::as_object);
        let keyed = nodes
            .into_iter()
            .flatten()
            .filter(|(_, node)| {
                let selection = node.get("name").and_then(Value::as_str) == Some("selection");
                let tested = node
                    .get("tests")
                    .is_some_and(|tests| tests.to_string().contains("\"$key\""));
                selection || tested
            })
            .map(|(id, _)| id.clone())
            .collect();
        let transforms = nodes
            .into_iter()
            .flatten()
            .map(|(id, node)| {
                let builtin = node.get("kind").and_then(Value::as_str) == Some("builtin");
                let name = node.get("name").and_then(Value::as_str).map(str::to_owned);
                (id.clone(), name.filter(|_| builtin))
            })
            .collect();
        let listed = document.get("pipes").and_then(Value::as_array);
        let pipes = listed
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(at, pipe)| {
                let text = |key: &str| pipe.get(key).and_then(Value::as_str).unwrap_or_default();
                let via = pipe.get("via").and_then(Value::as_array);
                Pipe {
                    from: end(text("from")),
                    to: end(text("to")),
                    via: via
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect(),
                    at: format!("/pipes/{at}"),
                }
            })
            .collect();
        Self {
            elements,
            hosts,
            transforms,
            pipes,
            keyed,
        }
    }

    /// The nodes `node` reaches through pipes and transforms, never past
    /// an element or a sink.
    fn downstream(&self, node: &str) -> BTreeSet<String> {
        let mut reached = BTreeSet::new();
        let mut stack = vec![node.to_owned()];
        while let Some(at) = stack.pop() {
            for pipe in self.pipes.iter().filter(|pipe| pipe.from.0 == at) {
                let hops = pipe.via.iter().chain(std::iter::once(&pipe.to.0));
                for hop in hops {
                    if reached.insert(hop.clone()) && self.transforms.contains_key(hop) {
                        stack.push(hop.clone());
                    }
                }
            }
        }
        reached
    }

    /// The pipes into `node.port`.
    fn into<'a>(&'a self, node: &'a str, port: &'a str) -> impl Iterator<Item = &'a Pipe> + 'a {
        self.pipes
            .iter()
            .filter(move |pipe| pipe.to.0 == node && pipe.to.1 == port)
    }

    /// Whether the table `table`'s rows are keyed: its value comes from a
    /// keyed transform.
    fn keyed_rows(&self, table: &str) -> bool {
        self.into(table, "value").any(|pipe| {
            let last = pipe.via.last().unwrap_or(&pipe.from.0);
            self.keyed.contains(last)
        })
    }

    /// Whether what `node` sends is edited, saved or remade: it reaches an
    /// editor, an item sink or a dispatch.
    fn acts(&self, node: &str) -> bool {
        self.downstream(node).iter().any(|hop| {
            let editor = self
                .elements
                .get(hop)
                .is_some_and(|(kind, _)| EDITORS.contains(&kind.as_str()));
            let sink = self
                .hosts
                .get(hop)
                .is_some_and(|kind| ITEM_WRITES.contains(&kind.as_str()) || kind == "dispatch");
            editor || sink
        })
    }

    /// The selection builtin's id: the panel's only one, else a name for the
    /// one to add.
    fn selection(&self) -> String {
        let found: Vec<&String> = self
            .transforms
            .iter()
            .filter(|(_, name)| name.as_deref() == Some("selection"))
            .map(|(id, _)| id)
            .collect();
        match found[..] {
            [only] => only.clone(),
            _ => "selection".to_owned(),
        }
    }

    /// The items source piped to the transform `script`, if one is.
    fn items_into(&self, script: &str) -> Option<&str> {
        let into = |pipe: &&Pipe| pipe.via.first().unwrap_or(&pipe.to.0) == script;
        self.pipes
            .iter()
            .filter(into)
            .map(|pipe| pipe.from.0.as_str())
            .find(|from| self.hosts.get(*from).is_some_and(|kind| kind == "items"))
    }

    /// Whether a transform reads the items: an items source is piped to it.
    fn reads_items(&self, transform: &str) -> bool {
        self.pipes.iter().any(|pipe| {
            let first = pipe.via.first().unwrap_or(&pipe.to.0);
            first == transform
                && self
                    .hosts
                    .get(&pipe.from.0)
                    .is_some_and(|kind| kind == "items")
        })
    }
}

/// Each element with an id under `element` (at `at`): its kind and pointer.
fn walk(element: &Value, at: &str, out: &mut BTreeMap<String, (String, String)>) {
    let kind = element
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if let Some(id) = element.get("id").and_then(Value::as_str) {
        out.insert(id.to_owned(), (kind.to_owned(), at.to_owned()));
    }
    let children = element.get("children").and_then(Value::as_array);
    for (index, child) in children.into_iter().flatten().enumerate() {
        walk(child, &format!("{at}/children/{index}"), out);
    }
}

/// A problem at `at`, with the hint to use the selection builtin.
fn problem(at: &str, message: String) -> Diagnostic {
    Diagnostic::new(Code::BadValue, at, message).with_hint(USE_SELECTION)
}

/// Every way `document` could tie an editor's edits or saves to the wrong
/// item, each at where it is: none for a panel that edits no kinds.
pub(crate) fn binding_problems(document: &Value) -> Vec<Diagnostic> {
    let edits = document.get("edits").and_then(Value::as_array);
    if edits.is_none_or(Vec::is_empty) {
        return Vec::new();
    }
    let panel = Panel::read(document);
    let mut problems = Vec::new();
    for (id, (kind, at)) in &panel.elements {
        if EDITORS.contains(&kind.as_str()) {
            problems.extend(editor_problems(&panel, id, at));
        }
    }
    problems.extend(index_problems(&panel));
    problems
}

/// What is wrong with how the editor `id` (at `at`) is bound.
fn editor_problems(panel: &Panel, id: &str, at: &str) -> Vec<Diagnostic> {
    let writes: Vec<(&String, &String)> = panel
        .downstream(id)
        .into_iter()
        .filter_map(|node| panel.hosts.get_key_value(&node))
        .filter(|(_, kind)| ITEM_WRITES.contains(&kind.as_str()))
        .collect();
    if writes.is_empty() {
        return Vec::new();
    }
    let Some(subject) = panel.into(id, "subject").next() else {
        let sinks: Vec<&str> = writes.iter().map(|(sink, _)| sink.as_str()).collect();
        let selection = panel.selection();
        let message = format!(
            "{id} edits the items {} saves, but nothing says which item it has open: pipe \
             `{selection}.subject` to `{id}.subject` ({selection} is the selection builtin, \
             {{\"kind\": \"builtin\", \"name\": \"selection\"}} in transforms)",
            sinks.join(" and ")
        );
        return vec![problem(at, message)];
    };
    let origin = subject.from.0.as_str();
    let from_origin =
        |sink: &str, port: &str| panel.into(sink, port).any(|pipe| pipe.from.0 == origin);
    let mut problems = Vec::new();
    for (sink, kind) in writes {
        let sink_at = format!("/sinks/{sink}");
        if kind == "item_part" {
            if !from_origin(sink, "target") {
                let message = format!(
                    "{sink} saves what {id} edits, so the item it saves must be the one {id} \
                     has open: pipe `{origin}.target` to `{sink}.target`"
                );
                problems.push(problem(&sink_at, message));
            }
            continue;
        }
        let port = match kind.as_str() {
            "item_update" => "update",
            _ => "delete",
        };
        let down = panel.downstream(id);
        let straight = panel
            .into(sink, port)
            .filter(|pipe| pipe.from.0 == id || down.contains(&pipe.from.0))
            .all(|pipe| pipe.from.0 == id && pipe.via.is_empty());
        if !straight && !from_origin(sink, "subject") {
            let message = format!(
                "{sink} changes the item a script names from what {id} sends, not the item \
                 {id} has open: pipe `{id}.submit` straight to `{sink}.{port}` (it says which \
                 item), or pipe `{origin}.subject` to `{sink}.subject`"
            );
            problems.push(problem(&sink_at, message));
        }
    }
    problems
}

/// Each table pick sent to a script that also reads the items: an item
/// picked by its row's place.
fn index_problems(panel: &Panel) -> Vec<Diagnostic> {
    panel
        .pipes
        .iter()
        .filter(|pipe| {
            let table = panel
                .elements
                .get(&pipe.from.0)
                .is_some_and(|(kind, _)| kind == "table");
            table
                && ["select", "click"].contains(&pipe.from.1.as_str())
                && !panel.keyed_rows(&pipe.from.0)
        })
        .filter_map(|pipe| {
            let first = pipe.via.first().unwrap_or(&pipe.to.0);
            let script = matches!(panel.transforms.get(first), Some(None));
            (script && panel.reads_items(first) && panel.acts(first)).then(|| {
                let selection = panel.selection();
                let items = panel.items_into(first).unwrap_or("<the items source>");
                let message = format!(
                    "{}.{} goes to {first}, a script that also reads the items: a pick by its \
                     row's place opens the wrong item when the list changes. Pick items with \
                     the selection builtin instead: pipe `{items}.value` to `{selection}.items`, \
                     `{}.{}` to `{selection}.select` and `{selection}.rows` to `{}.value`, and \
                     remove {first} from the pipes",
                    pipe.from.0, pipe.from.1, pipe.from.0, pipe.from.1, pipe.from.0
                );
                problem(&pipe.at, message)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
