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

use super::{cached_pattern, validate};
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
        _ => UNFIT.to_owned(),
    };
    Some(said)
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
