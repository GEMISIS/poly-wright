//! What a new object starts with, by its schema: the one rule the buttons
//! that add things (a row to a list, an item to a kind) and the checks on
//! kinds and panels share, so a kind that passes the check has no button
//! that adds something its own rules refuse.
//!
//! Why: 2026-11-14, magic-demo: "Add tile" added a row whose `name` was
//! blank, which the tile sheet's own pattern refuses, so the first press
//! of the button showed an error. Nothing chose that value by the schema
//! and nothing checked it.
//!
//! The rule is fixed, with nothing to guess: each property the object
//! must hold (its `required` ones, and each with a `default`) takes the
//! first of these that fits its schema ([`super::validate`]):
//!
//! 1. its `default`, and nothing else when it has one (a null one is
//!    none);
//! 2. its `const`, or the first of its `enum`;
//! 3. by its `type`: blank text, its `minimum` or zero, off, no entries,
//!    nothing, or an object started by this rule;
//! 4. for text that names the object ([`NAME_FIELDS`]) where blank does
//!    not fit: a numbered name no sibling has, as `tile_1` or `Tile 1`.
//!
//! When none fits, the property has no starting value and the error says
//! so, with the fix: give it a `default` that fits. Patterns are never
//! solved.

use serde_json::{Map, Value};

use super::{FieldError, LINK_MARK, humanize, problem, validate_at};
use crate::pointer;

/// The properties that name an object, in the order one is named by.
pub const NAME_FIELDS: [&str; 2] = ["title", "name"];

/// The most numbered names tried before a name is given up on.
const MOST_NAMES: usize = 10_000;

/// How a started object is named.
pub struct Names<'a> {
    /// What one such object is, as "tile" or `sound_effect`.
    pub noun: &'a str,
    /// Whether the property that names it ([`named`]) takes a numbered
    /// name even where blank would fit: a new item is `Sound effect 2`, a
    /// new row is blank when it may be.
    pub always: bool,
    /// Whether the name `name` is taken for the property `key`.
    pub taken: &'a dyn Fn(&str, &str) -> bool,
}

impl<'a> Names<'a> {
    /// Names for a row of a list of `noun`s, where `taken` says what the
    /// rows beside it hold ([`held`]).
    pub fn of_rows(noun: &'a str, taken: &'a dyn Fn(&str, &str) -> bool) -> Self {
        Self {
            noun,
            always: false,
            taken,
        }
    }
}

/// Whether one of `rows` holds `name` as its `key`: what is taken for a
/// row added beside them.
pub fn held(rows: &[Value], key: &str, name: &str) -> bool {
    rows.iter()
        .any(|row| row.get(key).and_then(Value::as_str) == Some(name))
}

/// The property of `properties` that names the object: the first of
/// [`NAME_FIELDS`] it has.
pub fn named(properties: &Map<String, Value>) -> Option<&'static str> {
    NAME_FIELDS
        .into_iter()
        .find(|field| properties.contains_key(*field))
}

/// `noun` as a name's stem that most patterns take: lowercase, with `_`
/// for anything that is no letter or digit ("Brand asset" is
/// `brand_asset`).
pub fn slug(noun: &str) -> String {
    noun.to_lowercase()
        .chars()
        .map(|letter| match letter.is_alphanumeric() {
            true => letter,
            false => '_',
        })
        .collect()
}

/// What a new object of the object `schema` starts with (the module's
/// rule), named by `names`; or the first property that has no starting
/// value, with a pointer to it and the fix. A property that is a link
/// ([`LINK_MARK`]) is not a field and is left out. An empty object for a
/// schema with no `properties`.
pub fn start(schema: &Value, names: &Names<'_>) -> Result<Map<String, Value>, FieldError> {
    start_at(schema, schema, names, "")
}

/// [`start`] for the object `schema` within `root`, whose value is at `at`.
fn start_at(
    root: &Value,
    schema: &Value,
    names: &Names<'_>,
    at: &str,
) -> Result<Map<String, Value>, FieldError> {
    let mut object = Map::new();
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return Ok(object);
    };
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|names| names.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let naming = named(properties).filter(|_| names.always);
    for (key, property) in properties {
        let wanted = required.contains(&key.as_str())
            || default_of(property).is_some()
            || naming == Some(key.as_str());
        if !wanted || property.get(LINK_MARK).is_some() {
            continue;
        }
        let here = pointer::push(at, key);
        let tries = candidates(root, property, key, names, &here)?;
        let mut why = String::from("its schema gives it no type to start from");
        let mut found = None;
        for candidate in tries {
            match first_problem(root, property, &here, &candidate) {
                None => {
                    found = Some(candidate);
                    break;
                }
                Some(problem) => why = problem,
            }
        }
        let Some(value) = found else {
            return Err(problem(&here, no_start(property, &why)));
        };
        object.insert(key.clone(), value);
    }
    Ok(object)
}

/// The `default` of `property`, when it gives one: a null default is no
/// value (a kind says so of a field an item may leave out).
fn default_of(property: &Value) -> Option<&Value> {
    property.get("default").filter(|default| !default.is_null())
}

/// Why the property `property` has no starting value, and the fix: its
/// `default` does not fit (`why`), or nothing the rule tries does.
fn no_start(property: &Value, why: &str) -> String {
    match default_of(property) {
        Some(_) => format!("has a \"default\" that does not fit: {why}; give it one that does"),
        None => format!("has no starting value that fits: {why}; give it a \"default\" that does"),
    }
}

/// What is first wrong with `value` as the value at `at` of the property
/// `property` within `root`, if anything.
fn first_problem(root: &Value, property: &Value, at: &str, value: &Value) -> Option<String> {
    let mut found = Vec::new();
    validate_at(root, property, value, at, 0, &mut found);
    found.into_iter().next().map(|error| error.message)
}

/// The values the rule tries for `property` (called `key`, at `here`), in
/// order.
fn candidates(
    root: &Value,
    property: &Value,
    key: &str,
    names: &Names<'_>,
    here: &str,
) -> Result<Vec<Value>, FieldError> {
    if let Some(default) = default_of(property) {
        return Ok(vec![default.clone()]);
    }
    if let Some(only) = property.get("const") {
        return Ok(vec![only.clone()]);
    }
    if let Some(first) = property
        .get("enum")
        .and_then(Value::as_array)
        .and_then(|options| options.first())
    {
        return Ok(vec![first.clone()]);
    }
    let kind = match property.get("type") {
        Some(Value::Array(kinds)) => kinds.first().and_then(Value::as_str),
        other => other.and_then(Value::as_str),
    };
    Ok(match kind {
        Some("string") => texts(key, names),
        Some("number" | "integer") => {
            vec![property.get("minimum").cloned().unwrap_or(Value::from(0))]
        }
        Some("boolean") => vec![Value::Bool(false)],
        Some("array") => vec![Value::Array(Vec::new())],
        Some("null") => vec![Value::Null],
        Some("object") => vec![Value::Object(start_at(root, property, names, here)?)],
        _ => Vec::new(),
    })
}

/// The texts tried for the property `key`: blank, and for one that names
/// the object a numbered name in each form; the names alone, readable
/// first, where a name is always given ([`Names::always`]).
fn texts(key: &str, names: &Names<'_>) -> Vec<Value> {
    let blank = Value::String(String::new());
    if !NAME_FIELDS.contains(&key) {
        return vec![blank];
    }
    let stem = slug(names.noun);
    let slugged = numbered(key, names, |n| format!("{stem}_{n}"));
    let label = humanize(names.noun);
    let readable = numbered(key, names, |n| format!("{label} {n}"));
    let tries = match names.always {
        true => [readable, slugged, None],
        false => [Some(blank), slugged, readable],
    };
    tries.into_iter().flatten().collect()
}

/// The first of the names `form` makes of 1, 2, 3… that is not taken for
/// `key`; none when [`MOST_NAMES`] of them are.
fn numbered(key: &str, names: &Names<'_>, form: impl Fn(usize) -> String) -> Option<Value> {
    (1..=MOST_NAMES)
        .map(form)
        .find(|name| !(names.taken)(key, name))
        .map(Value::String)
}

/// The lists of the object `schema` a form edits as rows, each with the
/// schema of one row: its array properties whose `items` are objects with
/// properties of their own.
pub fn row_lists(schema: &Value) -> Vec<(&str, &Value)> {
    schema
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, property)| property.get("type") == Some(&Value::from("array")))
        .filter_map(|(key, property)| Some((key.as_str(), property.get("items")?)))
        .filter(|(_, items)| {
            items.get("type") == Some(&Value::from("object"))
                && items
                    .get("properties")
                    .and_then(Value::as_object)
                    .is_some_and(|properties| !properties.is_empty())
        })
        .collect()
}

/// Endings of a word in "s" whose "s" is not a plural's to strip
/// ("Status", "Glass", "Axis", "Series"), or whose singular is not the
/// word less its "s" ("Entities", "Boxes", "Batches", "Houses").
const NOT_A_PLAIN_S: [&str; 8] = ["ss", "us", "is", "ies", "xes", "ches", "shes", "ses"];

/// What one row of a list labelled `label` is called, lowercase, for "Add
/// tile": its items' `title` (`each`); else, when the label is one word in
/// a plain plural "s", the word without it ("Tiles" is "tile"); else none,
/// and the caller says "row". Conservative: a wrong word is worse than a
/// plain one.
pub fn row_noun(label: &str, each: Option<&str>) -> Option<String> {
    if let Some(title) = each {
        return Some(title.to_lowercase());
    }
    let lower = label.to_lowercase();
    let plain = !lower.contains(' ')
        && lower.ends_with('s')
        && !NOT_A_PLAIN_S.iter().any(|tail| lower.ends_with(tail));
    plain.then(|| lower.trim_end_matches('s').to_owned())
}

/// What one row of the list `property`, the object's `key`, is called, as
/// its form says it ([`row_noun`] of its `title`, else of its name in
/// words): "row" when it has no plain name.
pub fn noun_of(key: &str, property: &Value) -> String {
    let label = property
        .get("title")
        .and_then(Value::as_str)
        .map_or_else(|| humanize(key), str::to_owned);
    let each = property.pointer("/items/title").and_then(Value::as_str);
    row_noun(&label, each).unwrap_or_else(|| "row".to_owned())
}

/// Why no row can be added to a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowProblem {
    /// The list: the property of the object that holds the rows.
    pub list: String,
    /// What has no starting value, with a pointer into the row.
    pub error: FieldError,
}

/// What stops a row being added to each row list of the object `schema`
/// ([`row_lists`]), a first row and a second beside it, named as its form
/// names them ([`noun_of`]): the same rows its Add button would add.
pub fn row_problems(schema: &Value) -> Vec<RowProblem> {
    let mut out = Vec::new();
    for (key, items) in row_lists(schema) {
        let noun = noun_of(key, &schema["properties"][key]);
        let mut rows: Vec<Value> = Vec::new();
        for _ in 0..2 {
            let taken = |column: &str, name: &str| held(&rows, column, name);
            match start(items, &Names::of_rows(&noun, &taken)) {
                Ok(row) => rows.push(Value::Object(row)),
                Err(error) => {
                    out.push(RowProblem {
                        list: key.to_owned(),
                        error,
                    });
                    break;
                }
            }
        }
    }
    out
}

/// Each property of the object `schema` whose `default` does not fit the
/// property's own rules, with a pointer to it and what is wrong: a form
/// shows a default as the value, and a new object starts with it.
pub fn default_problems(schema: &Value) -> Vec<FieldError> {
    let empty = Map::new();
    schema
        .get("properties")
        .and_then(Value::as_object)
        .unwrap_or(&empty)
        .iter()
        .filter(|(_, property)| property.get(LINK_MARK).is_none())
        .filter_map(|(key, property)| {
            let here = pointer::push("", key);
            let why = first_problem(schema, property, &here, default_of(property)?)?;
            Some(problem(&here, no_start(property, &why)))
        })
        .collect()
}

#[cfg(test)]
mod tests;
