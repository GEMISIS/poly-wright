//! A data file a task wrote that holds a copy of an item's field.
//!
//! A value the user tunes lives in one place, its item's values file
//! ([`bound::values_path`]), which the project's code reads. A copy of it
//! in another data file never follows a change: live run 9's tile map held
//! the beetle's speed and damage, and live run 10's held `flies_count: 5`,
//! its level's own `flies`, which still said 5 once the user tuned the
//! level to 14. The agents are told never to copy one; this is the check
//! that they didn't.
//!
//! When a task succeeds, each JSON file it added or changed (not a values
//! file, nor PolyWright's own, nor its scratch) is read against the items
//! it concerns: the items it is a part of, the items those link to, and
//! the items it names by key (`character/pond-beetle`). A member of it, at
//! any depth, is a copy of one of their fields when its value is the
//! field's, a number or a yes or no (words and lists are a file's own to
//! repeat: a title, the positions a fly count places), and its name is the
//! field's, give or take a count word, a plural, and the item's own name
//! (`flies_count` and `fly_count` for `flies`, `beetle_speed` for the
//! beetle's `speed`) ([`same_name`]). Each copy is said on the task's
//! result, for the Project Agent to have it removed: the file is the
//! agent's, and code may read the copy until it reads the values file.

use std::path::Path;

use polywright_context::bound;
use polywright_core::item::ItemRecord;
use serde_json::Value;

/// The words a member's name may add to a field's to count it.
const COUNT_WORDS: [&str; 6] = ["count", "num", "number", "total", "n", "of"];

/// What a copy of a field in `path`, written under `dir` (`written`), is
/// said as, for each one found against `items`.
pub(crate) fn copies(dir: &Path, written: &[String], items: &[ItemRecord]) -> Vec<String> {
    let homes: Vec<String> = items
        .iter()
        .map(|item| bound::values_path(item.kind.as_str(), &item.id.0))
        .collect();
    let own = |path: &str| {
        path.starts_with(&format!("{}/", polywright_context::MARKER_DIR))
            || path.starts_with(&format!("{}/", polywright_core::landing::SCRATCH))
    };
    let mut said = Vec::new();
    for path in written {
        if !path.ends_with(".json") || own(path) || homes.contains(path) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(dir.join(path)) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        for item in concerned(path, &text, items) {
            for (field, held) in &item.fields {
                if !(held.is_number() || held.is_boolean()) {
                    continue;
                }
                for member in members(&value) {
                    let (name, copy) = member;
                    if same_value(copy, held) && same_name(name, field, item) {
                        said.push(format!(
                            "{path} holds `{name}: {copy}`, a copy of {}'s `{field}`, which \
                             lives in {}: a change the user makes there never reaches the copy. \
                             Have it removed, and the code read the values file instead.",
                            item.key(),
                            bound::values_path(item.kind.as_str(), &item.id.0)
                        ));
                    }
                }
            }
        }
    }
    said
}

/// The items the file at `path`, reading `text`, concerns: those it is a
/// part of, those they link to, and those it names by key.
fn concerned<'a>(path: &str, text: &str, items: &'a [ItemRecord]) -> Vec<&'a ItemRecord> {
    let owners: Vec<&ItemRecord> = items
        .iter()
        .filter(|item| item.parts.iter().any(|part| part.path.as_str() == path))
        .collect();
    items
        .iter()
        .filter(|item| {
            let key = item.key();
            owners.iter().any(|owner| owner.key() == key)
                || owners.iter().any(|owner| {
                    owner
                        .refs
                        .iter()
                        .any(|link| link.kind == item.kind && link.id == item.id)
                })
                || text.contains(&key.to_string())
        })
        .collect()
}

/// Every member of `value`, at any depth, by name: an object's members
/// and theirs, and those of each object in a list.
fn members(value: &Value) -> Vec<(&str, &Value)> {
    let mut found = Vec::new();
    match value {
        Value::Object(map) => {
            for (name, inner) in map {
                found.push((name.as_str(), inner));
                found.extend(members(inner));
            }
        }
        Value::Array(list) => found.extend(list.iter().flat_map(members)),
        _ => {}
    }
    found
}

/// Whether `copy` is `held`: the same number, or the same yes or no.
fn same_value(copy: &Value, held: &Value) -> bool {
    match (copy.as_f64(), held.as_f64()) {
        (Some(copy), Some(held)) => copy == held,
        _ => copy.is_boolean() && copy == held,
    }
}

/// Whether a member called `name` names `item`'s `field`: their words are
/// the same once count words ([`COUNT_WORDS`]) and the item's own name
/// and kind are left out of the member's, and plurals made singular.
fn same_name(name: &str, field: &str, item: &ItemRecord) -> bool {
    let own: Vec<String> = words(&item.id.0)
        .into_iter()
        .chain(words(item.kind.as_str()))
        .collect();
    let field = words(field);
    let named: Vec<String> = words(name)
        .into_iter()
        .filter(|word| !own.contains(word) || field.contains(word))
        .collect();
    !field.is_empty() && named == field
}

/// The words of `name`, split at anything not a letter or digit and where
/// a capital follows a small letter, lowercase, singular, count words
/// ([`COUNT_WORDS`]) left out.
fn words(name: &str) -> Vec<String> {
    let mut split = String::new();
    let mut before = None;
    for c in name.chars() {
        let boundary = !c.is_ascii_alphanumeric()
            || before.is_some_and(|b: char| b.is_ascii_lowercase() && c.is_ascii_uppercase());
        if boundary {
            split.push(' ');
        }
        if c.is_ascii_alphanumeric() {
            split.push(c.to_ascii_lowercase());
        }
        before = Some(c);
    }
    split
        .split_whitespace()
        .filter(|word| !COUNT_WORDS.contains(word))
        .map(singular)
        .collect()
}

/// `word` made singular: `flies` is `fly`, `beetles` is `beetle`, and
/// `glass` stays.
fn singular(word: &str) -> String {
    if let Some(stem) = word.strip_suffix("ies").filter(|stem| stem.len() > 1) {
        return format!("{stem}y");
    }
    match word.strip_suffix('s') {
        Some(stem) if stem.len() > 2 && !stem.ends_with('s') => stem.to_owned(),
        _ => word.to_owned(),
    }
}

#[cfg(test)]
mod tests;
