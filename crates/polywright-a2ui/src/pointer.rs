//! JSON Pointers ([RFC 6901](https://www.rfc-editor.org/rfc/rfc6901)):
//! checking their escapes, resolving relative ones, and writing through them.
//!
//! Reading goes through [`serde_json::Value::pointer`], which implements the
//! same RFC; this module adds what it lacks: rejecting bad escapes, paths
//! relative to a template item, and writes that create objects.

use serde_json::{Map, Value};

use crate::{A2uiError, document::describe};

/// Why a path with a stray `~` is wrong, for messages.
const BAD_ESCAPE: &str =
    r#"every "~" must be followed by 0 or 1 ("~0" means "~" and "~1" means "/")"#;

/// Checks `path`'s escapes: every `~` must start `~0` or `~1`.
pub(crate) fn check(path: &str) -> Result<(), &'static str> {
    let mut chars = path.chars();
    while let Some(c) = chars.next() {
        if c == '~' && !matches!(chars.next(), Some('0' | '1')) {
            return Err(BAD_ESCAPE);
        }
    }
    Ok(())
}

/// The absolute pointer `path` names when read inside the template item at
/// `item` (an absolute pointer, or `""` for the data root): an absolute path
/// as is, `""` as the item itself, and anything else below the item.
pub(crate) fn absolute(path: &str, item: &str) -> String {
    if path.starts_with('/') {
        path.to_owned()
    } else if path.is_empty() {
        item.to_owned()
    } else {
        format!("{item}/{path}")
    }
}

/// Writes `value` at the absolute pointer `path` in `data`; see
/// [`crate::set_value`].
pub(crate) fn set_value(data: &mut Value, path: &str, value: Value) -> Result<(), A2uiError> {
    let bad = |why: String| A2uiError::Path(format!("{path:?}: {why}"));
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
