//! The inputs a run graph declares (`[[graph.inputs]]`), read one way
//! everywhere: what a start may send, what an installed agent takes, and
//! whether its work goes in `task`.
//!
//! A declaration without a name is no input. A type is the word under
//! `type.kind` (`text` when it says none), as PolyWright writes graphs and
//! as it reads an installed blueprint back.

use std::collections::BTreeSet;

use serde_json::Value;

/// The input a start's work goes in.
pub const TASK: &str = "task";

/// The one input type PolyWright can supply: its values are text.
pub const TEXT: &str = "text";

/// One input a graph declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredInput {
    /// Its name, as a start's `inputs` names it.
    pub name: String,
    /// Whether a start must give it.
    pub required: bool,
    /// Its type in a word, such as `text` or `bool`.
    pub kind: String,
    /// What it is for; empty when it says nothing.
    pub description: String,
}

impl DeclaredInput {
    /// Whether PolyWright can give it: its values are text.
    pub fn is_text(&self) -> bool {
        self.kind == TEXT
    }
}

/// Every input `graph` declares, in order.
pub fn declared(graph: &Value) -> Vec<DeclaredInput> {
    let inputs = graph.get("inputs").and_then(Value::as_array);
    inputs
        .into_iter()
        .flatten()
        .filter_map(|input| {
            let text = |value: &Value| value.as_str().map(str::to_string);
            Some(DeclaredInput {
                name: text(&input["name"])?,
                required: input["required"].as_bool() == Some(true),
                kind: text(&input["type"]["kind"]).unwrap_or_else(|| TEXT.to_string()),
                description: text(&input["description"]).unwrap_or_default(),
            })
        })
        .collect()
}

/// The names of the inputs `graph` declares.
pub fn names(graph: &Value) -> BTreeSet<String> {
    declared(graph)
        .into_iter()
        .map(|input| input.name)
        .collect()
}

/// Whether a start of `graph` sends its work in `task`: a graph that
/// declares no inputs at all takes it, as every graph PolyWright wrote
/// before inputs were declared did; one that declares inputs takes it only
/// when `task` is among them.
pub fn takes_task(graph: &Value) -> bool {
    let names = names(graph);
    names.is_empty() || names.contains(TASK)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn inputs_are_read_with_their_type_and_whether_each_is_required() {
        let graph = json!({ "inputs": [
            { "name": "task", "required": true },
            { "name": "strict", "type": { "kind": "bool" }, "description": "How hard." },
            { "required": true },
        ] });
        let read = declared(&graph);
        assert_eq!(read.len(), 2);
        assert_eq!(
            read[0],
            DeclaredInput {
                name: "task".to_string(),
                required: true,
                kind: TEXT.to_string(),
                description: String::new(),
            }
        );
        assert!(read[0].is_text() && !read[1].is_text());
        assert_eq!(read[1].description, "How hard.");
        assert_eq!(
            names(&graph).into_iter().collect::<Vec<_>>(),
            ["strict", "task"]
        );
    }

    #[test]
    fn task_goes_to_a_graph_that_declares_it_or_declares_nothing() {
        assert!(takes_task(&json!({})));
        assert!(takes_task(&json!({ "inputs": [] })));
        assert!(takes_task(&json!({ "inputs": [{ "name": "task" }] })));
        assert!(!takes_task(&json!({ "inputs": [{ "name": "topic" }] })));
    }
}
