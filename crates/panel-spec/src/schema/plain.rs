//! What is wrong with a value, said to the person typing it.
//!
//! [`super::validate`] says what a value breaks in words an agent fixes a
//! schema by (`"Grass" does not match "^[a-z][a-z0-9_-]{0,63}$"`). A
//! person typing a name into a form can do nothing with a pattern: they
//! need to be told what to type. [`plain`] says the same problems as a
//! sentence about the value, with no pattern, pointer or keyword in it.
//!
//! Why: 2026-11-14, the first hints by a cell showed the raw pattern.

use serde_json::Value;

use super::{FieldError, UNIQUE_MARK, cached_pattern, humanize, validate};
use crate::contract::NAME_PATTERN;

/// What says, beside a `pattern`, what text fits it, as a sentence for
/// the person typing (`"x-pattern-hint": "Use a date like 2026-01-31."`).
/// An annotation: a kind's author gives it for a pattern of their own.
pub const PATTERN_HINT: &str = "x-pattern-hint";

/// What fits [`NAME_PATTERN`], the pattern of a tile's, a state's, a
/// piece's or an entity's name.
pub const NAME_SAYS: &str =
    "Use lowercase letters, digits, _ or -, starting with a letter (64 at most).";

/// What is wrong with `value` for the property `property`, as a sentence
/// for the person who typed it; `None` when it fits. Never a pattern or a
/// keyword: what to type instead.
pub fn plain(property: &Value, value: &Value) -> Option<String> {
    if validate(property, value).is_empty() {
        return None;
    }
    if let Some(said) = wrong_type(property, value) {
        return Some(said.to_owned());
    }
    let number = |key: &str| property.get(key).and_then(Value::as_f64);
    let said = match value {
        Value::String(text) if text.is_empty() => "This can't be blank.".to_owned(),
        Value::String(text) => of_text(property, text),
        Value::Number(given) => {
            let given = given.as_f64().unwrap_or_default();
            match (number("minimum"), number("maximum")) {
                (Some(least), _) if given < least => format!("This can't be less than {least}."),
                (_, Some(most)) if given > most => format!("This can't be more than {most}."),
                _ => UNFIT.to_owned(),
            }
        }
        Value::Object(held) => missing(property, held),
        Value::Array(items) => {
            let count = |key: &str| property.get(key).and_then(Value::as_u64);
            let length = items.len() as u64;
            match (count("minItems"), count("maxItems")) {
                (Some(least), _) if length < least => format!("It needs at least {least}."),
                (_, Some(most)) if length > most => format!("It can have {most} at most."),
                _ => UNFIT.to_owned(),
            }
        }
        _ => UNFIT.to_owned(),
    };
    Some(said)
}

/// What the object `held` lacks that `property` says it must hold, by
/// the name its form shows; else that it doesn't fit.
fn missing(property: &Value, held: &serde_json::Map<String, Value>) -> String {
    let lacked = property
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .find(|key| !held.contains_key(*key));
    match lacked {
        Some(key) => format!("It needs its {}.", label(&property["properties"][key], key)),
        None => UNFIT.to_owned(),
    }
}

/// What `property`, called `key`, is called to people: its `title`, else
/// its name in words.
fn label(property: &Value, key: &str) -> String {
    property
        .get("title")
        .and_then(Value::as_str)
        .map_or_else(|| humanize(key), str::to_owned)
}

/// What is wrong at `pointer` of `value`, which `schema` refuses there,
/// for a person: where it is, by the names a form shows ("Tiles, row 2,
/// Name"; empty for the value itself), and what is wrong ([`plain`]). A
/// value that fits its own rules there breaks its list's: a name another
/// row has ([`UNIQUE_MARK`]).
pub fn said_at(schema: &Value, value: &Value, pointer: &str) -> (String, String) {
    let mut place: Vec<String> = Vec::new();
    let (mut rules, mut held) = (schema, value);
    // The property a row of the list being walked is named once by.
    let mut unique = None;
    for token in pointer.split('/').skip(1) {
        match (held, token.parse::<usize>()) {
            (Value::Array(_), Ok(row)) => {
                place.push(format!("row {}", row + 1));
                unique = rules.get(UNIQUE_MARK).and_then(Value::as_str);
                (rules, held) = (&rules["items"], &held[row]);
            }
            _ => {
                let property = &rules["properties"][token];
                place.push(label(property, token));
                unique = unique.filter(|key| *key == token);
                (rules, held) = (property, &held[token]);
            }
        }
    }
    let what = plain(rules, held).unwrap_or_else(|| match (unique, held.as_str()) {
        (Some(_), Some(name)) => format!("Another row is already called {name}."),
        _ => UNFIT.to_owned(),
    });
    (place.join(", "), what)
}

/// Each text property of the object `schema`, and of a row of each of
/// its lists, whose `pattern` no person is told how to fit: one with no
/// [`PATTERN_HINT`] that is not [`NAME_PATTERN`] (which has its own
/// words). With a pointer to it and the fix: a form shows the hint to the
/// person typing, and never the pattern.
pub fn hint_problems(schema: &Value) -> Vec<FieldError> {
    let own = unhinted(schema, "");
    let rows = super::start::row_lists(schema)
        .into_iter()
        .flat_map(|(list, items)| unhinted(items, &crate::pointer::push("", list)));
    own.into_iter().chain(rows).collect()
}

/// The properties of the object `schema`, at `at`, with a pattern and no
/// words for it.
fn unhinted(schema: &Value, at: &str) -> Vec<FieldError> {
    let empty = serde_json::Map::new();
    schema
        .get("properties")
        .and_then(Value::as_object)
        .unwrap_or(&empty)
        .iter()
        .filter(|(_, property)| {
            let pattern = property.get("pattern").and_then(Value::as_str);
            pattern.is_some_and(|pattern| pattern != NAME_PATTERN)
                && property.get(PATTERN_HINT).is_none()
        })
        .map(|(key, _)| FieldError {
            pointer: crate::pointer::push(at, key),
            message: format!(
                "has a \"pattern\" but no \"{PATTERN_HINT}\": say what fits it in a sentence \
                 for the person typing, such as \"Use a date like 2026-01-31.\" (they are \
                 shown that, never the pattern)"
            ),
        })
        .collect()
}

/// What `value` should be instead, when it is not of the one `type`
/// `property` names: text where a number goes, a fraction where a whole
/// number does.
fn wrong_type(property: &Value, value: &Value) -> Option<&'static str> {
    match (property.get("type")?.as_str()?, value) {
        ("integer", Value::Number(given)) if !given.is_i64() && !given.is_u64() => {
            Some("This needs to be a whole number.")
        }
        ("integer" | "number", Value::Number(_)) => None,
        ("integer", _) => Some("This needs to be a whole number."),
        ("number", _) => Some("This needs to be a number."),
        ("string", Value::String(_)) | ("boolean", Value::Bool(_)) => None,
        ("string", _) => Some("This needs to be text."),
        ("boolean", _) => Some("This needs to be on or off."),
        _ => None,
    }
}

/// What is said of a value that fits no rule this module has words for.
const UNFIT: &str = "This value doesn't fit here.";

/// What is wrong with the text `text`, not blank, that `property` refuses.
fn of_text(property: &Value, text: &str) -> String {
    let count = |key: &str| property.get(key).and_then(Value::as_u64);
    let length = text.chars().count() as u64;
    if let Some(least) = count("minLength").filter(|least| length < *least) {
        return format!("Use at least {least} characters.");
    }
    if let Some(most) = count("maxLength").filter(|most| length > *most) {
        return format!("Use {most} characters or fewer.");
    }
    if property.get("enum").is_some() {
        return "Pick one of the choices.".to_owned();
    }
    let pattern = property.get("pattern").and_then(Value::as_str);
    let off =
        pattern.filter(|pattern| cached_pattern(pattern).is_ok_and(|regex| !regex.is_match(text)));
    match off {
        Some(pattern) => property
            .get(PATTERN_HINT)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| (pattern == NAME_PATTERN).then(|| NAME_SAYS.to_owned()))
            .unwrap_or_else(|| "This isn't written the way this field needs.".to_owned()),
        None => UNFIT.to_owned(),
    }
}

#[cfg(test)]
mod tests;
