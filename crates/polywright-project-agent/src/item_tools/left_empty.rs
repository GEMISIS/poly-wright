//! What save_item and keep_attachment say of the fields they leave empty.
//!
//! A kind's field that takes a fixed set of values is not required, so an
//! item made without it is made. The model that skipped it may not know it
//! did: this line tells it, with the values, so it can set one the request
//! already answered. Nothing is filled and nothing is refused.

use polywright_context::kind::{ChoiceField, KindCatalog};
use serde_json::{Map, Value};

/// The most values the line gives for a field; the rest are counted. Every
/// field is named, so the model can look the rest of its values up.
const MOST_VALUES: usize = 8;

/// The fixed-value fields of `kind` the save leaves empty: with no value in
/// `after`, and, for an item that existed, a value in `before`. A default
/// the kind gives counts as a value, as a reader falls back to it.
pub(crate) fn left_empty(
    catalog: &KindCatalog,
    kind: &str,
    before: Option<&Map<String, Value>>,
    after: &Map<String, Value>,
) -> Vec<ChoiceField> {
    let mut now = catalog.choices_left_empty(kind, after);
    if let Some(before) = before {
        now.retain(|choice| catalog.holds_value(kind, before, &choice.name));
    }
    now
}

/// The line saying `empty` was left empty, with each field's values, by
/// name: "mood (calm or tense); tags (any of fast, small)". Every field is
/// named; no more than [`MOST_VALUES`] values are given for one. Nothing
/// when none was left empty.
pub(crate) fn line(empty: &[ChoiceField]) -> Option<String> {
    if empty.is_empty() {
        return None;
    }
    let fields: Vec<String> = empty.iter().map(field).collect();
    Some(format!(
        "Left empty: {}. Set any the request already answers with save_item.",
        fields.join("; ")
    ))
}

/// `choice` as its name and its values in brackets.
fn field(choice: &ChoiceField) -> String {
    let shown: Vec<&str> = choice
        .values
        .iter()
        .take(MOST_VALUES)
        .map(String::as_str)
        .collect();
    let more = choice.values.len().saturating_sub(MOST_VALUES);
    let values = match (shown.split_last(), more, choice.several) {
        (_, 1.., _) => format!("{}, and {more} more", shown.join(", ")),
        (Some((last, rest)), 0, false) if !rest.is_empty() => {
            format!("{} or {last}", rest.join(", "))
        }
        _ => shown.join(", "),
    };
    let any = if choice.several { "any of " } else { "" };
    format!("{} ({any}{values})", choice.name)
}

#[cfg(test)]
mod tests;
