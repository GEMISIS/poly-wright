//! JSON Pointers ([RFC 6901](https://www.rfc-editor.org/rfc/rfc6901)):
//! checking their escapes, building them for diagnostics, and writing
//! through them.
//!
//! Reading goes through [`serde_json::Value::pointer`], which implements
//! the same RFC; this module adds what it lacks. Ported from
//! `polywright-a2ui` (copied, not depended on).

use serde_json::{Map, Value};

/// Why a path with a stray `~` is wrong, for messages.
const BAD_ESCAPE: &str =
    r#"every "~" must be followed by 0 or 1 ("~0" means "~" and "~1" means "/")"#;

/// How much of a wrong value [`describe`] quotes, in characters.
const EXCERPT: usize = 60;

/// Checks `path`'s escapes: every `~` must start `~0` or `~1`.
pub fn check(path: &str) -> Result<(), &'static str> {
    let mut chars = path.chars();
    while let Some(c) = chars.next() {
        if c == '~' && !matches!(chars.next(), Some('0' | '1')) {
            return Err(BAD_ESCAPE);
        }
    }
    Ok(())
}

/// `token` escaped for a pointer: `~` as `~0`, `/` as `~1`.
pub fn escape(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

/// `base` with one more token: `push("/ui", "children")` is
/// `/ui/children`.
pub fn push(base: &str, token: &str) -> String {
    format!("{base}/{}", escape(token))
}

/// The absolute pointer `path` names when read inside the item at `item`
/// (an absolute pointer, or `""` for the root): an absolute path as is,
/// `""` as the item itself, and anything else below the item.
pub fn absolute(path: &str, item: &str) -> String {
    if path.starts_with('/') {
        path.to_owned()
    } else if path.is_empty() {
        item.to_owned()
    } else {
        format!("{item}/{path}")
    }
}

/// Writes `value` at the absolute pointer `path` in `data`, creating
/// objects along the way. A failing write changes nothing; the message
/// says why, prefixed with the quoted path.
pub fn set_value(data: &mut Value, path: &str, value: Value) -> Result<(), String> {
    let bad = |why: String| format!("{path:?}: {why}");
    let Some(tokens) = path.strip_prefix('/') else {
        return Err(bad(
            r#"an edit path must be an absolute JSON Pointer such as "/todos/0/done""#.to_owned(),
        ));
    };
    check(path).map_err(|why| bad(why.to_owned()))?;
    let mut target = data;
    for token in tokens.split('/') {
        target = step(target, &token.replace("~1", "/").replace("~0", "~")).map_err(bad)?;
    }
    *target = value;
    Ok(())
}

/// The member or element `token` of `target`, created (as `null`) in an
/// object; a `null` target becomes an object first.
///
/// Only existing arrays and scalars can fail, and everything created on the
/// way is a fresh object, so a failing write changes nothing.
fn step<'a>(target: &'a mut Value, token: &str) -> Result<&'a mut Value, String> {
    if target.is_null() {
        *target = Value::Object(Map::new());
    }
    match target {
        Value::Object(members) => Ok(members.entry(token.to_owned()).or_insert(Value::Null)),
        Value::Array(items) => {
            let len = items.len();
            index(token)
                .and_then(|at| items.get_mut(at))
                .ok_or_else(|| {
                    format!(
                        "{token:?} is not an existing index of the {len}-item array there; \
                         an edit replaces an element and cannot append one"
                    )
                })
        }
        scalar => Err(format!(
            "{token:?} cannot be written inside {}",
            describe(scalar)
        )),
    }
}

/// `token` as an array index: decimal digits with no sign or leading zero.
fn index(token: &str) -> Option<usize> {
    token
        .parse::<usize>()
        .ok()
        .filter(|at| at.to_string() == token)
}

/// `value`'s kind and a short excerpt of it, for messages: `a string "h3"`.
pub fn describe(value: &Value) -> String {
    let kind = match value {
        Value::Null => return "null".to_owned(),
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    };
    let json = value.to_string();
    if json.chars().count() > EXCERPT {
        let head: String = json.chars().take(EXCERPT).collect();
        format!("{kind} {head}...")
    } else {
        format!("{kind} {json}")
    }
}

#[cfg(test)]
mod tests;
