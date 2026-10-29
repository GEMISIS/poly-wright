//! A new item's starting fields, made its own among its kind's items.
//!
//! A panel's New button starts an item from its kind's defaults and a
//! numbered name (`Level 1`). Live run 8's New level made `Level 1`, level
//! number 1, beside `Level 1: Pondside Hop`, level number 1: two items
//! nobody could tell apart. So, against the kind's other items:
//!
//! - **A numbered name** (`<words> <n>` in `title` or `name`) is taken when
//!   another item is called it, or called it and more after a mark that is
//!   no letter or digit (`Level 1: Pondside Hop`, `Level 1 - Intro`, but not
//!   `Level 10`): the new one takes the first number free.
//! - **An ordinal** (an integer field whose name says it numbers or orders
//!   the items: `level_number`, `index`, `order`, `position`, ...) still at
//!   its schema's default takes the first number from that default, within
//!   its `minimum` and `maximum`, that no other item has; with none free it
//!   keeps the default. Two items with one ordinal are ambiguous (which is
//!   level 1?), while two with one speed are fine: any other field keeps its
//!   default.
//!
//! A name or ordinal the user or an agent chose is kept: only a numbered
//! name and a value equal to the default are what a New button fills in.

use serde_json::{Map, Value};

/// The fields that name an item, first found first.
pub const NAME_FIELDS: [&str; 2] = ["title", "name"];

/// The words in a field's name that say it numbers or orders the items.
const ORDINAL_WORDS: [&str; 9] = [
    "number", "num", "no", "index", "order", "position", "rank", "seq", "sequence",
];

/// The words in a field's name that say it counts or bounds something
/// (`number_of_lives`, `max_index`), which no ordinal does.
const AMOUNT_WORDS: [&str; 6] = ["of", "count", "total", "max", "min", "per"];

/// Whether `field` names an ordinal: one of its words (split at `_`, `-`,
/// spaces and lower-to-upper case changes) numbers or orders (`number`,
/// `index`, `order`, `position`, ...) and none counts or bounds (`of`,
/// `count`, `max`, ...).
pub fn ordinal(field: &str) -> bool {
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut lower = false;
    for ch in field.chars() {
        let split = !ch.is_alphanumeric() || (lower && ch.is_uppercase());
        if split && !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        if ch.is_alphanumeric() {
            word.push(ch.to_ascii_lowercase());
        }
        lower = ch.is_lowercase();
    }
    words.push(word);
    let has = |list: &[&str]| words.iter().any(|word| list.contains(&word.as_str()));
    has(&ORDINAL_WORDS) && !has(&AMOUNT_WORDS)
}

/// Whether `name` is taken by one of `labels`: one is called it, or called
/// it and more after a mark that is no letter or digit, ignoring case.
pub fn name_taken(name: &str, labels: &[String]) -> bool {
    let name = name.to_lowercase();
    labels.iter().any(|label| {
        let label = label.to_lowercase();
        label.strip_prefix(&name).is_some_and(|rest| {
            rest.chars()
                .next()
                .is_none_or(|next| !next.is_alphanumeric())
        })
    })
}

/// `name` as a numbered name: its words before the number, when it ends in
/// one after a space.
fn numbered(name: &str) -> Option<&str> {
    let (base, number) = name.rsplit_once(' ')?;
    let digits = !number.is_empty() && number.chars().all(|ch| ch.is_ascii_digit());
    (digits && !base.trim().is_empty()).then_some(base)
}

/// What an item is called, by its `fields`: its first name field.
fn label(fields: &Map<String, Value>) -> Option<String> {
    NAME_FIELDS
        .iter()
        .find_map(|field| fields.get(*field)?.as_str().map(str::to_owned))
}

/// Make `fields`, a new item's of a kind whose fields `schema` describes,
/// its own among `others` (the kind's other items' fields): a numbered
/// name taken is renumbered, and an ordinal still at its default another
/// item has takes the first free one. Returns what changed, by field.
pub fn fresh_fields(
    schema: &Value,
    fields: &mut Map<String, Value>,
    others: &[&Map<String, Value>],
) -> Vec<String> {
    let mut changed = Vec::new();
    let labels: Vec<String> = others.iter().filter_map(|other| label(other)).collect();
    let named = NAME_FIELDS
        .iter()
        .find(|field| fields.contains_key(**field));
    if let Some(field) = named
        && let Some(name) = fields[*field].as_str().map(str::to_owned)
        && let Some(base) = numbered(&name)
        && name_taken(&name, &labels)
    {
        // Fewer labels than numbers: one is always free.
        let free = (1u64..)
            .map(|n| format!("{base} {n}"))
            .find(|name| !name_taken(name, &labels))
            .unwrap_or_default();
        fields.insert((*field).to_owned(), Value::from(free));
        changed.push((*field).to_owned());
    }
    let properties = schema["properties"].as_object().into_iter().flatten();
    for (field, property) in properties {
        let integer = property["type"] == "integer";
        let Some(default) = property["default"].as_i64() else {
            continue;
        };
        if !integer || !ordinal(field) || fields.get(field) != Some(&Value::from(default)) {
            continue;
        }
        let used: Vec<i64> = others
            .iter()
            .filter_map(|other| other.get(field)?.as_i64())
            .collect();
        if !used.contains(&default) {
            continue;
        }
        let least = property["minimum"]
            .as_i64()
            .unwrap_or(i64::MIN)
            .max(default);
        let most = property["maximum"].as_i64().unwrap_or(i64::MAX);
        let free = (least..=most)
            .take(used.len() + 1)
            .find(|n| !used.contains(n));
        if let Some(free) = free {
            fields.insert(field.clone(), Value::from(free));
            changed.push(field.clone());
        }
    }
    changed
}

#[cfg(test)]
mod tests;
