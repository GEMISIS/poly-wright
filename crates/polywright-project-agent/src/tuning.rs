//! Which of an item's values the project's code reads, so a panel tunes
//! only values that change something.
//!
//! A panel that tunes a character's speed is a promise that the game moves
//! at that speed; code with a speed constant of its own breaks it, and the
//! slider does nothing. The rule is exact: a value a panel can tune (a
//! number or a switch in its kind's fields) is read by the code when some
//! code file of the project names the field, as a whole word
//! ([`crate::references::code_files`]): code that reads it from the item's
//! record names it, and the slice's code is asked to
//! ([`crate::slice_landed::VALUES`]). With no code in the project at all,
//! nothing is said: a project with no code has nothing to read them.
//!
//! The panel designer is told which values the code reads (its `jobs`
//! input, [`crate::slice`]), and a panel that tunes one no code reads is a
//! gap ([`untuned`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use panel_spec::spec::PanelSpec;
use serde_json::Value;

use polywright_core::kind::KindCatalog;

use crate::gaps::{Subjects, bound_kind};
use crate::service::Service;

/// The pack that edits an item's fields.
pub(crate) const FIELD_EDIT: &str = "ctl.field_edit";

/// The field types a panel tunes.
pub(crate) const TUNABLE: [&str; 3] = ["number", "integer", "boolean"];

/// The fields of `schema` (a kind's fields schema) a panel tunes: its
/// numbers and switches.
pub(crate) fn tunable(schema: &Value) -> BTreeSet<String> {
    let fields = schema["properties"].as_object().into_iter().flatten();
    fields
        .filter(|(_, field)| {
            field["type"]
                .as_str()
                .is_some_and(|kind| TUNABLE.contains(&kind))
        })
        .map(|(name, _)| name.clone())
        .collect()
}

/// Whether `text` names `word` as a whole word: no letter, digit or `_`
/// next to it.
pub(crate) fn names_word(text: &str, word: &str) -> bool {
    let part = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(word).any(|(at, _)| {
        let before = text.get(..at).and_then(|text| text.chars().next_back());
        let after = text
            .get(at + word.len()..)
            .and_then(|text| text.chars().next());
        !before.is_some_and(part) && !after.is_some_and(part)
    })
}

/// Which of `words` the code under `root` names, or `None` when the
/// project has no code ([`crate::references::code_files`], documents left
/// out).
pub(crate) fn read_by_code(root: &Path, words: &BTreeSet<String>) -> Option<BTreeSet<String>> {
    let files = crate::references::code_files(root);
    let texts: Vec<String> = files
        .iter()
        .filter(|file| !crate::references::document(file))
        .filter_map(|file| crate::references::small_text(&root.join(file)))
        .collect();
    if texts.is_empty() {
        return None;
    }
    let read = words
        .iter()
        .filter(|word| texts.iter().any(|text| names_word(text, word)))
        .cloned();
    Some(read.collect())
}

/// The fields of `fields` (each kind's tunable ones) no code under `root`
/// reads, by kind: none when the project has no code.
pub(crate) fn unread(
    root: &Path,
    fields: &BTreeMap<String, BTreeSet<String>>,
) -> BTreeMap<String, BTreeSet<String>> {
    let words: BTreeSet<String> = fields.values().flatten().cloned().collect();
    let Some(read) = read_by_code(root, &words) else {
        return BTreeMap::new();
    };
    fields
        .iter()
        .map(|(kind, names)| (kind.clone(), names - &read))
        .filter(|(_, names)| !names.is_empty())
        .collect()
}

/// The fields of their kind that `specs`' field editors tune and no code
/// reads ([`Subjects::unread`]), a line each.
pub(crate) fn untuned(subjects: &Subjects, specs: &[(PanelSpec, String)]) -> Vec<String> {
    let mut lines = Vec::new();
    for (spec, _) in specs {
        for instance in spec.header.iter().chain(&spec.components) {
            let Some(kind) = bound_kind(spec, instance, &subjects.links) else {
                continue;
            };
            let Some(unread) = subjects.unread.get(&kind) else {
                continue;
            };
            let edits = instance
                .controllers
                .iter()
                .filter(|pack| pack.id == FIELD_EDIT);
            for pack in edits {
                let named = pack
                    .params
                    .get("fields")
                    .or_else(|| instance.props.get("fields"));
                let fields = named.and_then(Value::as_array).into_iter().flatten();
                for field in fields.filter_map(Value::as_str) {
                    if unread.contains(field) {
                        lines.push(format!(
                            "{} tunes the {kind}'s {field}, which no code of the project reads: \
                             tuning it changes nothing until the code reads it from the item.",
                            spec.title
                        ));
                    }
                }
            }
        }
    }
    lines
}

/// What the `jobs` input says of an item's values: those the code reads,
/// then those it doesn't, of its kind's `tunable` fields, by `read`
/// (`None`: the project has no code, so nothing is said).
pub(crate) fn values_words(tunable: &BTreeSet<String>, read: Option<&BTreeSet<String>>) -> String {
    let Some(read) = read.filter(|_| !tunable.is_empty()) else {
        return String::new();
    };
    let (reads, unread): (Vec<&String>, Vec<&String>) =
        tunable.iter().partition(|field| read.contains(*field));
    let join = |fields: &[&String]| {
        let fields: Vec<&str> = fields.iter().map(|field| field.as_str()).collect();
        fields.join(", ")
    };
    let mut words = Vec::new();
    if !reads.is_empty() {
        words.push(format!("values the code reads: {}", join(&reads)));
    }
    if !unread.is_empty() {
        words.push(format!(
            "values no code reads, so tune none: {}",
            join(&unread)
        ));
    }
    words.join("; ")
}

impl Service {
    /// The fields a panel can tune of each of the project's own kinds
    /// ([`tunable`]), by kind; a kind with none is left out.
    pub(crate) fn tunable_fields(&self) -> BTreeMap<String, BTreeSet<String>> {
        let Ok((catalog, _)) = self.kinds() else {
            return BTreeMap::new();
        };
        let own = self.seen().kinds;
        KindCatalog::kinds(&catalog)
            .into_iter()
            .filter(|kind| own.contains(&kind.id.to_string()))
            .map(|kind| {
                let fields = kind.fields.as_ref().map(tunable).unwrap_or_default();
                (kind.id.to_string(), fields)
            })
            .filter(|(_, fields)| !fields.is_empty())
            .collect()
    }
}

#[cfg(test)]
mod tests;
