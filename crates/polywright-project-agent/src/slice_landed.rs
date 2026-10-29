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
//! - a tile set's pictures with their tiles' names (its `tile_names`, in
//!   order, from 0), so a layout the code writes names its tiles as the
//!   set does ([`crate::layouts`]); a set kept as one sheet, with its
//!   index ([`sheet_index`]: its tile size, columns and rows, and each
//!   tile's name and cell), so the code cuts each tile where it is. Live
//!   run 14's coder was told only the sheet's path and size, wrote that
//!   "no landed tileset index defines a tile_names order", and ordered the
//!   tiles by where its map first used them.

use polywright_backend::tools::SlicePlanned;
use polywright_core::creation::CreationRecord;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::pieces::{Sheet, TILE_SIZE, names_of, tile_of};
use serde_json::Value;

use crate::service::Service;

/// What the code task is told before the parts that landed.
pub(crate) const LANDED: &str = "Made by the project's own agents before this task, and \
    landed on their items. Load each file from exactly the path listed, never a path of your \
    own, as the type listed (an audio/mpeg file is an MP3, so loop it as one). A sprite sheet's \
    frames and a tile sheet's tiles are where its index puts them: cut them by the index, \
    never by a guess:";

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

/// What a tile set's picture at `place` (from 0) among its pictures is
/// called, by its `names` (its `tile_names`): `, tile 0: grass-top`; empty
/// when it names none there.
pub(crate) fn tile_named(names: &[String], place: usize) -> String {
    names
        .get(place)
        .filter(|name| !name.is_empty())
        .map(|name| format!(", tile {place}: {name}"))
        .unwrap_or_default()
}

/// The index of a tile set's one picture, `dims` big, when it is a sheet
/// of the tiles the item's `fields` name ([`names_of`]) at its tile size
/// ([`TILE_SIZE`]): compact JSON of where each tile is ([`Sheet::index`]).
/// `None` when the item names no tiles or says no tile size, and when the
/// picture isn't a whole grid of tiles holding every one named.
pub(crate) fn sheet_index(
    fields: &serde_json::Map<String, Value>,
    dims: Option<(u32, u32)>,
) -> Option<String> {
    let tile = fields.get(TILE_SIZE).and_then(tile_of)?;
    let names = names_of(fields);
    let (width, height) = dims?;
    let sheet = Sheet {
        size: (width, height),
        tile,
    };
    let whole = width % tile.0 == 0 && height % tile.1 == 0;
    let holds = !names.is_empty() && names.len() <= sheet.cells() as usize;
    (whole && holds).then(|| sheet.index(&names).to_string())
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
                    .is_some_and(|slot| slot.animation.is_some())
            };
            let names = item
                .as_ref()
                .and_then(crate::layouts::TileSetOf::of)
                .map(|set| set.names)
                .unwrap_or_default();
            let pictures: Vec<&str> = parts
                .iter()
                .filter(|part| part.blob.mime_type.as_str().starts_with("image/"))
                .map(|part| part.path.as_str())
                .collect();
            let files: Vec<String> = parts
                .iter()
                .map(|part| {
                    let mut file = format!("{} ({}", part.path, part.blob.mime_type);
                    if let Some((width, height)) = part.blob.dims() {
                        file.push_str(&format!(", {width}x{height}"));
                    }
                    let place = pictures.iter().position(|at| *at == part.path.as_str());
                    if let Some(place) = place.filter(|_| pictures.len() > 1) {
                        file.push_str(&tile_named(&names, place));
                    }
                    file.push(')');
                    let fields = item.as_ref().map(|item| &item.fields);
                    let sheet = fields.filter(|_| place.is_some() && pictures.len() == 1);
                    let tiles = sheet.and_then(|fields| sheet_index(fields, part.blob.dims()));
                    if let Some(tiles) = tiles {
                        file.push_str(&format!(", its index: {tiles}"));
                    }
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
