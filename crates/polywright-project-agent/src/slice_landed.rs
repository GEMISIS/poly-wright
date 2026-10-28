//! What the slice's code task is told of the media that landed before it.
//!
//! The slice's code runs after its media ([`crate::slice_build::pieces`]),
//! never beside it: code that loads a sprite sheet or a track has to name
//! the file its agent landed, and cut a sheet as its index says, and
//! neither is known before the media agent is done. A media agent picks
//! its file's name and its sheet's layout as it goes (the kind's layout and
//! animation say what it should be, the run decides what it is), so paths
//! fixed up front would bind the agents to names they can still miss.
//! What landed is read from the items themselves ([`Service::slice_landed`]):
//!
//! - each part a media piece filled, with every file it holds, its type
//!   and size, and, for an animated part, its index's text, so frames are
//!   cut where the index puts them;
//! - each part a media piece did not fill, with how its piece went, so the
//!   code names no path for it;
//! - the slice's items' values (numbers and switches) and the record that
//!   keeps them, so the code reads a value a panel tunes rather than a
//!   constant of its own.

use polywright_backend::tools::SlicePlanned;
use polywright_core::creation::CreationRecord;
use polywright_core::item::ItemKey;
use serde_json::Value;

use crate::service::Service;

/// What the code task is told before the parts that landed.
pub(crate) const LANDED: &str = "Made by the project's own agents before this task, and \
    landed on their items. Load each file from exactly the path listed, never a path of your \
    own, as the type listed (an audio/mpeg file is an MP3, so loop it as one). A sprite sheet's \
    frames are where its index puts them: cut them by the index, never by a guess:";

/// What the code task is told before the parts that did not land.
pub(crate) const MISSING: &str = "Planned, but not made, so no file is there: name no path \
    for it, keep running without it, and say so in your summary:";

/// What the code task is told before the items' values.
pub(crate) const VALUES: &str = "The items' values, which the user tunes in PolyWright's \
    panels. Code that uses one reads it at run time from the item's record listed (a YAML \
    file: the value under its `fields:`), falling back to the value listed only when the \
    record can't be read, and names what holds it after the field (move_speed), so a change \
    made in a panel changes the project. Never keep a value of your own for one:";

/// The longest index the code task is shown whole, in bytes.
pub(crate) const MAX_INDEX: usize = 3_000;

/// What landed for the slice's code: a line each.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Landed {
    /// The parts media pieces filled, with their files.
    pub(crate) parts: Vec<String>,
    /// The parts media pieces did not fill, with how each went.
    pub(crate) missing: Vec<String>,
    /// The slice's items' values, with their records.
    pub(crate) values: Vec<String>,
}

impl Landed {
    /// What the code task is told of it, a section each, or nothing.
    pub(crate) fn words(&self) -> String {
        let sections = [
            (LANDED, &self.parts),
            (MISSING, &self.missing),
            (VALUES, &self.values),
        ];
        let told: Vec<String> = sections
            .into_iter()
            .filter(|(_, lines)| !lines.is_empty())
            .map(|(head, lines)| format!("{head}\n{}", lines.join("\n")))
            .collect();
        told.join("\n\n")
    }
}

/// The values among `fields` a panel tunes: numbers and switches, in
/// `name = value` form, in the record's order.
pub(crate) fn tuned(fields: &serde_json::Map<String, Value>) -> Vec<String> {
    fields
        .iter()
        .filter(|(_, value)| value.is_number() || value.is_boolean())
        .map(|(name, value)| format!("{name} = {value}"))
        .collect()
}

/// The record of the item `key` (`kind/id`), relative to the project.
pub(crate) fn record_path(key: &str) -> String {
    format!(
        "{}/{}/{key}.{}",
        polywright_context::MARKER_DIR,
        polywright_context::backend::ITEMS_DIR,
        polywright_context::backend::RECORD_EXTENSION
    )
}

/// `text` as compact JSON, when it is JSON and no longer than
/// [`MAX_INDEX`].
pub(crate) fn compact_index(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    let compact = value.to_string();
    (compact.len() <= MAX_INDEX).then_some(compact)
}

impl Service {
    /// What landed of `plan`'s media, by its items now, with how each
    /// piece went in `record`.
    pub(crate) fn slice_landed(&self, plan: &SlicePlanned, record: &CreationRecord) -> Landed {
        let catalog = self.kinds().ok().map(|(catalog, _)| catalog);
        let mut landed = Landed::default();
        let mut seen = Vec::new();
        for (at, media) in plan.media.iter().enumerate() {
            let slot = media.slot.trim().to_string();
            if seen.contains(&(media.item.clone(), slot.clone())) {
                continue;
            }
            seen.push((media.item.clone(), slot.clone()));
            let item = ItemKey::parse(&media.item)
                .ok()
                .and_then(|key| self.store.load_item(&key).ok().flatten());
            let parts: Vec<_> = item
                .iter()
                .flat_map(|item| &item.parts)
                .filter(|part| slot.is_empty() || part.slot == slot)
                .collect();
            let named = match slot.as_str() {
                "" => media.item.clone(),
                slot => format!("{}'s {slot}", media.item),
            };
            if parts.is_empty() {
                let how = how_it_went(record, at);
                landed.missing.push(format!("- {named}: {how}"));
                continue;
            }
            let animated = |part: &str| {
                let kind = media.item.split_once('/').map(|(kind, _)| kind);
                let found = catalog.as_ref().zip(kind);
                found
                    .and_then(|(catalog, kind)| catalog.slot(kind, part))
                    .is_some_and(|slot| slot.animation.is_some())
            };
            let files: Vec<String> = parts
                .iter()
                .map(|part| {
                    let mut file = format!("{} ({}", part.path, part.blob.mime_type);
                    if let Some((width, height)) = part.blob.dims() {
                        file.push_str(&format!(", {width}x{height}"));
                    }
                    file.push(')');
                    let json = part.blob.mime_type.as_str() == "application/json";
                    let index = (json && animated(&part.slot))
                        .then(|| {
                            std::fs::read_to_string(self.project.root.join(part.path.as_str()))
                        })
                        .and_then(Result::ok)
                        .and_then(|text| compact_index(&text));
                    if let Some(index) = index {
                        file.push_str(&format!(", its index: {index}"));
                    }
                    file
                })
                .collect();
            landed
                .parts
                .push(format!("- {named}: {}", files.join("; ")));
        }
        for planned in &plan.items {
            let key = format!("{}/{}", planned.kind, planned.item);
            let fields = ItemKey::parse(&key)
                .ok()
                .and_then(|key| self.store.load_item(&key).ok().flatten())
                .map(|item| item.fields)
                .unwrap_or_default();
            let values = tuned(&fields);
            if !values.is_empty() {
                let record = record_path(&key);
                landed
                    .values
                    .push(format!("- {key}, in {record}: {}", values.join(", ")));
            }
        }
        landed
    }
}

/// How the media piece at `at` in the plan went, by `record`: the first of
/// its pieces' outcomes that says something other than done, or that it
/// made nothing.
fn how_it_went(record: &CreationRecord, at: usize) -> String {
    let part = format!("{}media_{at}", polywright_core::creation::SLICE_PART);
    let fanned = format!("{part}_");
    let outcomes = record
        .slice_done
        .iter()
        .filter(|(done, _)| **done == part || done.starts_with(&fanned))
        .map(|(_, how)| how.as_str());
    let failed = outcomes
        .into_iter()
        .find(|how| *how != crate::slice_build::DONE);
    match failed {
        Some(how) => how.to_string(),
        None => "its agent landed no file".to_string(),
    }
}

#[cfg(test)]
mod tests;
