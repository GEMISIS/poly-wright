//! Which of an item's values the project's code reads, so a panel tunes
//! only values that change something.
//!
//! A panel that tunes a character's speed is a promise that the game moves
//! at that speed; code with a speed constant of its own breaks it, and the
//! slider does nothing. So a value a panel can tune (a number or a switch
//! in its kind's fields) is read by the code only when it is bound to it
//! ([`polywright_context::bound`]): it is a member of the item's values
//! file and some code file names that file (by its path, or its folder for
//! a path the code builds), or it is bound to a constant the code still
//! defines once. A field the code merely names is not read: live run 7's
//! code named every field while parsing PolyWright's own records, which a
//! project's code never reads. With no code in the project at all,
//! nothing is said: a project with no code has nothing to read them.
//!
//! The panel designer is told which values the code reads (its `jobs`
//! input, [`crate::slice`]), and a panel that tunes one no code reads is a
//! gap ([`untuned`]), as is code that reads `.polywright/` and an item
//! whose bound files disagree with it ([`Service::binding_gaps`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use panel_spec::spec::PanelSpec;
use serde_json::Value;

use polywright_context::bound::{self, VALUES_SLOT};
use polywright_core::item::ItemRecord;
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

/// The code files under `root` with their texts
/// ([`crate::references::code_files`], documents left out).
pub(crate) fn code_texts(root: &Path) -> Vec<(String, String)> {
    let files = crate::references::code_files(root);
    files
        .into_iter()
        .filter(|file| !crate::references::document(file))
        .filter_map(|file| {
            let text = crate::references::small_text(&root.join(&file))?;
            Some((file, text))
        })
        .collect()
}

/// The fields of `record` the code (`texts`, under `root`) reads: the
/// members of its values file when some code names that file or its
/// folder, and the fields bound to a constant the code defines once.
pub(crate) fn read_fields(
    root: &Path,
    record: &ItemRecord,
    texts: &[(String, String)],
) -> BTreeSet<String> {
    let mut read = BTreeSet::new();
    let values = record.parts.iter().filter(|part| part.slot == VALUES_SLOT);
    for part in values {
        let path = part.path.as_str();
        let folder = path
            .rsplit_once('/')
            .map(|(folder, _)| format!("{folder}/"));
        let named = texts.iter().any(|(_, text)| {
            text.contains(path) || folder.as_ref().is_some_and(|folder| text.contains(folder))
        });
        let members = std::fs::read(root.join(path))
            .ok()
            .and_then(|bytes| bound::values_of(&bytes).ok());
        if let (true, Some(members)) = (named, members) {
            read.extend(members.keys().cloned());
        }
    }
    for binding in &record.constants {
        if bound::defined_here(root, &binding.path, &binding.name) == Some(1) {
            read.insert(binding.field.clone());
        }
    }
    read
}

/// The fields of `fields` (each kind's tunable ones) that some item of
/// that kind among `items` doesn't have read by the code under `root`
/// ([`read_fields`]), by kind: none when the project has no code.
pub(crate) fn unread(
    root: &Path,
    items: &[ItemRecord],
    fields: &BTreeMap<String, BTreeSet<String>>,
) -> BTreeMap<String, BTreeSet<String>> {
    let texts = code_texts(root);
    if texts.is_empty() {
        return BTreeMap::new();
    }
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for item in items.iter().filter(|item| item.tombstone.is_none()) {
        let Some(tunable) = fields.get(item.kind.as_str()) else {
            continue;
        };
        let left = tunable - &read_fields(root, item, &texts);
        if !left.is_empty() {
            out.entry(item.kind.to_string()).or_default().extend(left);
        }
    }
    out
}

/// The code files among `texts` that read PolyWright's own folder, a gap
/// line each.
pub(crate) fn own_folder_reads(texts: &[(String, String)]) -> Vec<String> {
    let marker = format!("{}/", polywright_context::MARKER_DIR);
    texts
        .iter()
        .filter(|(_, text)| text.contains(&marker))
        .map(|(file, _)| {
            format!(
                "{file} reads PolyWright's own {marker} folder, which the project's code never \
                 may: bind the values it needs through a values file or marked constants instead."
            )
        })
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
                             tuning it changes nothing until it is bound to the code, through \
                             the item's values file or a marked constant.",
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

    /// The fields a panel can tune that no code reads, by kind
    /// ([`unread`]).
    pub(crate) fn unread_fields(&self) -> BTreeMap<String, BTreeSet<String>> {
        let items = self.store.load_all_items().unwrap_or_default();
        unread(&self.project.root, &items, &self.tunable_fields())
    }

    /// The gaps in how the project's values are bound, a line each: code
    /// that reads PolyWright's own folder, and each place an item and the
    /// files its values are bound to disagree ([`bound::drift`]).
    pub(crate) fn binding_gaps(&self) -> Vec<String> {
        let root = &self.project.root;
        let mut lines = own_folder_reads(&code_texts(root));
        let catalog = self.kinds().map(|(catalog, _)| catalog).unwrap_or_default();
        let read =
            |path: &panel_spec::path::ProjectPath| std::fs::read(root.join(path.as_str())).ok();
        for item in self.store.load_all_items().unwrap_or_default() {
            let drift = bound::drift(&catalog, &item, &read);
            lines.extend(drift.into_iter().map(|line| format!("{line}.")));
        }
        lines
    }
}

#[cfg(test)]
mod tests;
