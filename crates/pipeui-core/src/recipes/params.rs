//! A recipe's parameters: the values an agent fills in to make the recipe
//! its own panel (a file's path, a command's argv, the kind of items it
//! edits), each with a JSON Schema and the places in the panel it goes.
//!
//! [`instantiate`] checks the values against their schemas and sets each
//! at its places, so the panel comes out wired exactly as the recipe is,
//! with the agent's values in it: no copying a whole document by hand. A
//! value that is a list of parts reshapes the panel instead ([`Shape`]).
//! Every recipe takes [`TITLE`] and [`DESCRIPTION`] besides its own.

use serde_json::{Map, Value, json};

use super::Recipe;
use super::shapes::Shape;
use crate::schema;

/// A value a recipe takes when it is made into a panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Param {
    /// Its name, as the agent passes it.
    pub name: &'static str,
    /// What it is, in a line.
    pub description: &'static str,
    /// Its JSON Schema, as JSON text.
    pub schema: &'static str,
    /// Where it goes: JSON Pointers into the panel document, each set to
    /// the value.
    pub at: &'static [&'static str],
    /// The transforms whose inline tests hold only for the recipe's own
    /// value: their tests are left out once it is set.
    pub retests: &'static [&'static str],
    /// How its value reshapes the panel beyond its places ([`Shape`]), such
    /// as a tab per doc of a list.
    pub shape: Option<Shape>,
}

/// The panel's title, in a word or two; its heading says it too.
pub const TITLE: Param = Param {
    name: "title",
    description: "The panel's title, in a word or two; its heading says it too.",
    schema: r#"{"type": "string", "minLength": 1}"#,
    at: &["/title"],
    retests: &[],
    shape: None,
};

/// What the panel is for.
pub const DESCRIPTION: Param = Param {
    name: "description",
    description: "What the panel is for, in a sentence.",
    schema: r#"{"type": "string"}"#,
    at: &["/description"],
    retests: &[],
    shape: None,
};

/// A project file's path, relative to the project.
pub const PATH_SCHEMA: &str = r#"{"type": "string", "minLength": 1}"#;

/// A command's argv: the program, then its arguments.
pub const ARGV_SCHEMA: &str = r#"{"type": "array", "items": {"type": "string"}, "minItems": 1}"#;

/// An id: lowercase letters, digits, `-` and `_`.
pub const ID_SCHEMA: &str = r#"{"type": "string", "pattern": "^[a-z0-9][a-z0-9_-]*$"}"#;

/// The parameters every recipe takes, then `recipe`'s own.
pub fn all(recipe: &Recipe) -> Vec<Param> {
    [TITLE, DESCRIPTION]
        .into_iter()
        .chain(recipe.params.iter().copied())
        .collect()
}

/// `recipe`'s parameters as one JSON Schema: an object of them, none
/// required, no others allowed.
pub fn schema_of(recipe: &Recipe) -> Value {
    let properties: Map<String, Value> = all(recipe)
        .iter()
        .map(|param| {
            let mut schema = parse(param.schema);
            schema["description"] = json!(param.description);
            (param.name.to_owned(), schema)
        })
        .collect();
    json!({"type": "object", "properties": properties, "additionalProperties": false})
}

/// `recipe`'s panel document with `values` (an object of its parameters)
/// set at their places: checked against their schemas, the inline tests
/// a value makes stale left out, and the heading that said the recipe's
/// title saying the new one. `Err` says every value that doesn't fit, and
/// what the recipe takes.
pub fn instantiate(recipe: &Recipe, values: &Value) -> Result<Value, String> {
    let empty = Map::new();
    let values = match values {
        Value::Null => &empty,
        Value::Object(values) => values,
        _ => return Err(format!("params is an object. {}", takes(recipe))),
    };
    let params = all(recipe);
    let mut wrong = Vec::new();
    for (name, value) in values {
        let Some(param) = params.iter().find(|param| param.name == name) else {
            wrong.push(format!("{} takes no {name:?}", recipe.name));
            continue;
        };
        let problems = schema::validate(&parse(param.schema), value);
        wrong.extend(problems.iter().map(|problem| {
            let at = match problem.pointer.as_str() {
                "" => String::new(),
                pointer => format!(" at {pointer}"),
            };
            format!("{name}{at}: {}", problem.message)
        }));
    }
    if !wrong.is_empty() {
        return Err(format!("{}. {}", wrong.join("; "), takes(recipe)));
    }
    let mut doc = recipe.document();
    let old_title = doc["title"].clone();
    for param in &params {
        let Some(value) = values.get(param.name) else {
            continue;
        };
        for at in param.at {
            if let Some(slot) = doc.pointer_mut(at) {
                *slot = value.clone();
            }
        }
        for transform in param.retests {
            let node = doc.pointer_mut(&format!("/transforms/{transform}"));
            if let Some(Value::Object(node)) = node {
                node.remove("tests");
            }
        }
        if let Some(shape) = param.shape {
            shape.apply(&mut doc, value);
        }
    }
    if let Some(title) = values.get(TITLE.name) {
        retitle(&mut doc["ui"], &old_title, title);
    }
    Ok(doc)
}

/// What `recipe` takes, for an agent that passed something else.
pub fn takes(recipe: &Recipe) -> String {
    let named: Vec<String> = all(recipe)
        .iter()
        .map(|param| format!("{} ({}): {}", param.name, param.schema, param.description))
        .collect();
    format!("{} takes: {}", recipe.name, named.join("; "))
}

/// Every `text` element under `ui` saying `old` says `new` instead.
fn retitle(ui: &mut Value, old: &Value, new: &Value) {
    if ui["kind"] == "text" && ui["text"] == *old {
        ui["text"] = new.clone();
    }
    let children = ui.get_mut("children").and_then(Value::as_array_mut);
    for child in children.into_iter().flatten() {
        retitle(child, old, new);
    }
}

/// `text` as JSON: the schemas here are written by hand, and a test holds
/// each one to parse.
fn parse(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or(Value::Null)
}
