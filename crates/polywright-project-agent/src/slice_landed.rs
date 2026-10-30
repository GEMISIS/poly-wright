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
//! - the slice's items' values (numbers and switches), each item's values
//!   file, and the two ways to bind them ([`VALUES`]): a values file the
//!   code loads, or named constants marked for PolyWright
//!   ([`polywright_context::bound`]). The code never reads PolyWright's own
//!   `.polywright/` folder: live run 7's coder, told to read the values
//!   "from the item's record", parsed `.polywright/items/*.yaml` at run time
//!   with a YAML reader of its own. Each value carries its field's unit
//!   (its schema's `unit:` format), and the code uses it as that: live run
//!   8's coder used a hop height of 260 px as the jump's speed, so the frog
//!   rose 38 px. A value drives only what its name says: live run 11's
//!   coder, told never to keep a value of its own, played the track at
//!   `tempo / 128` speed and looped it at its 16 s `duration`, which cut a
//!   30.8 s file; a field that describes the file is left unread instead.
//! - each part's contract and spec ([`Service::part_context`]), so the
//!   code reads the part as its contract documents it: a tile sheet's tile
//!   `i` is the spec's `tiles[i]`, in its grid's cell `i`, row by row, and a
//!   map's cells name those tiles.

use polywright_backend::tools::SlicePlanned;
use polywright_core::creation::CreationRecord;
use polywright_core::item::{ItemKey, ItemRecord};
use serde_json::Value;

use crate::service::Service;

/// What the code task is told before the parts that landed.
pub(crate) const LANDED: &str = "Made by the project's own agents before this task, and \
    landed on their items. Load each file from exactly the path listed, never a path of your \
    own, as the type listed. A sound loops only when its contract below says `loop: true`, and \
    plays once otherwise. A sprite sheet's frames are where its index puts them: cut them by \
    the index, never by a guess:";

/// What the code task is told before the parts that did not land.
pub(crate) const MISSING: &str = "Planned, but not made, so no file is there: name no path \
    for it, keep running without it, and say so in your summary:";

/// What the code task is told before the items' values.
pub(crate) const VALUES: &str = "The items' values, which the user tunes in PolyWright's \
    panels. The project's code never reads PolyWright's own `.polywright/` folder (not its \
    records, not anything in it). Bind the values one way for the whole project, picked by \
    how it is built, and say which in your summary. A values file, for a project that ships \
    data files and loads them at run time (a Godot, web or Python game): write each item's \
    values as a JSON object of its fields (`{\"speed\": 120}`) at exactly the values file \
    listed, and load it at run time; PolyWright rewrites it when a panel changes a value. \
    Constants, for a project whose values are compiled in: define each value once, as a named \
    constant with a plain literal, and end its line with a comment `polywright: \
    <item>.<field>` (`const MOVE_SPEED := 120.0 # polywright: character/frog-hero.speed`); \
    PolyWright rewrites that literal when a panel changes the value. Either way, never keep a \
    value of your own for one. A value drives only what its name says: a field that describes \
    an item's own file (a track's tempo or duration, a sound's length) is a fact about it, \
    never how it plays (not a playback speed, a pitch or a loop point), and is left unread \
    when nothing the task asks for uses it for what it says. A value with a unit means what \
    its unit says: a height in px is how high, so a jump's speed is worked out from it, never \
    the number used as a speed:";

/// The longest index the code task is shown whole, in bytes; a longer one
/// goes with the task as its item's file ([`Landed::attached`]).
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
    /// The items (`kind/id`) handed to the task with their files, for an
    /// index too long to show in its line: the task reads it whole there.
    pub(crate) attached: Vec<String>,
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
/// `name = value` form, in the record's order, each followed by its unit
/// when its kind's fields `schema` gives one (`hop_height = 260 px`).
pub(crate) fn tuned(
    fields: &serde_json::Map<String, Value>,
    schema: Option<&Value>,
) -> Vec<String> {
    let unit = |name: &str| {
        let format = schema?["properties"][name]["format"].as_str()?;
        let unit = format.strip_prefix("unit:")?.trim();
        (!unit.is_empty()).then(|| format!(" {unit}"))
    };
    fields
        .iter()
        .filter(|(_, value)| value.is_number() || value.is_boolean())
        .map(|(name, value)| format!("{name} = {value}{}", unit(name).unwrap_or_default()))
        .collect()
}

/// Where the values file of the item `key` (`kind/id`) goes: the one its
/// values part holds, else [`polywright_context::bound::values_path`].
pub(crate) fn values_file(item: Option<&ItemRecord>, key: &str) -> String {
    let held = item
        .into_iter()
        .flat_map(|item| &item.parts)
        .find(|part| part.slot == polywright_context::bound::VALUES_SLOT);
    let (kind, id) = key.split_once('/').unwrap_or((key, key));
    held.map_or_else(
        || polywright_context::bound::values_path(kind, id),
        |part| part.path.to_string(),
    )
}

/// How an animated part's index is told to the code task: never passed
/// over in silence, since the code cuts the sheet by it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum IndexTold {
    /// Shown whole in its line, as compact JSON.
    Shown(String),
    /// Longer than [`MAX_INDEX`] by this many bytes: the item's files go
    /// with the task, and the line says to read it there.
    TooLong(usize),
    /// Not JSON, or not readable: the line says so.
    Unreadable,
}

/// `text`, an index's, as the code task is told it ([`IndexTold`]).
pub(crate) fn compact_index(text: &str) -> IndexTold {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return IndexTold::Unreadable;
    };
    let compact = value.to_string();
    match compact.len() <= MAX_INDEX {
        true => IndexTold::Shown(compact),
        false => IndexTold::TooLong(compact.len()),
    }
}

impl Service {
    /// What landed of `plan`'s media, by its items now, with how each
    /// piece went in `record`.
    pub(crate) fn slice_landed(&self, plan: &SlicePlanned, record: &CreationRecord) -> Landed {
        let every: Vec<usize> = (0..plan.media.len()).collect();
        let mut landed = self.media_landed(plan, record, &every);
        let catalog = self.kinds().ok().map(|(catalog, _)| catalog);
        for planned in &plan.items {
            let key = format!("{}/{}", planned.kind, planned.item);
            let item = ItemKey::parse(&key)
                .ok()
                .and_then(|key| self.store.load_item(&key).ok().flatten());
            let fields = item.as_ref().map(|item| item.fields.clone());
            let schema = catalog
                .as_ref()
                .and_then(|catalog| catalog.get(&planned.kind))
                .and_then(|kind| kind.fields.clone());
            let values = tuned(&fields.unwrap_or_default(), schema.as_ref());
            if !values.is_empty() {
                let file = values_file(item.as_ref(), &key);
                landed.values.push(format!(
                    "- {key} (values file: {file}): {}",
                    values.join(", ")
                ));
            }
        }
        landed
    }

    /// What landed of the media pieces of `plan` at the places `which`, by
    /// their items now, with how each piece went in `record`: their parts
    /// and what is missing, never the items' values.
    pub(crate) fn media_landed(
        &self,
        plan: &SlicePlanned,
        record: &CreationRecord,
        which: &[usize],
    ) -> Landed {
        let catalog = self.kinds().ok().map(|(catalog, _)| catalog);
        let mut landed = Landed::default();
        let mut seen = Vec::new();
        for (at, media) in plan.media.iter().enumerate() {
            if !which.contains(&at) {
                continue;
            }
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
                    .is_some_and(|slot| slot.animation().is_some())
            };
            let mut files = Vec::new();
            for part in &parts {
                let mut file = format!("{} ({}", part.path, part.blob.mime_type);
                if let Some((width, height)) = part.blob.dims() {
                    file.push_str(&format!(", {width}x{height}"));
                }
                file.push(')');
                let json = part.blob.mime_type.as_str() == "application/json";
                if json && animated(&part.slot) {
                    let text = std::fs::read_to_string(self.project.root.join(part.path.as_str()));
                    let told = text.map_or(IndexTold::Unreadable, |text| compact_index(&text));
                    match told {
                        IndexTold::Shown(index) => file.push_str(&format!(", its index: {index}")),
                        IndexTold::TooLong(bytes) => {
                            file.push_str(&format!(
                                ", its index is {bytes} bytes, too long to show here: the item's \
                                 files go with this task, so read it whole from the attached {}",
                                part.path
                            ));
                            if !landed.attached.contains(&media.item) {
                                landed.attached.push(media.item.clone());
                            }
                        }
                        IndexTold::Unreadable => file.push_str(
                            ", its index could not be read as JSON: cut nothing by a guess, and \
                             say so in your summary",
                        ),
                    }
                }
                files.push(file);
            }
            let mut slots: Vec<&str> = parts.iter().map(|part| part.slot.as_str()).collect();
            slots.dedup();
            let contracts: Vec<String> = item
                .iter()
                .flat_map(|item| {
                    slots
                        .iter()
                        .filter_map(|slot| self.part_context(item, slot))
                })
                .map(|mut context| {
                    // The file's schema is the writer's; the code reads the
                    // part by its spec.
                    context.as_object_mut().map(|object| {
                        object.remove("file_schema");
                        object.remove("summary")
                    });
                    context.to_string()
                })
                .collect();
            let mut line = format!("- {named}: {}", files.join("; "));
            for context in contracts {
                line.push_str(&format!("; its contract: {context}"));
            }
            landed.parts.push(line);
        }
        landed
    }
}

/// How the media piece at `at` in the plan went, by `record`: its outcome
/// when that says something other than done, else that it made nothing.
fn how_it_went(record: &CreationRecord, at: usize) -> String {
    let part = format!("{}media_{at}", polywright_core::creation::SLICE_PART);
    let failed = record
        .slice_done
        .get(&part)
        .filter(|how| how.as_str() != crate::slice_build::DONE);
    match failed {
        Some(how) => how.to_string(),
        None => "its agent landed no file".to_string(),
    }
}

#[cfg(test)]
mod tests;
