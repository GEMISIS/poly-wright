//! A part's file held to its contract: the checks every writer and reader
//! of a JSON part shares, and what a writer is told of the part.
//!
//! A JSON part is checked by its contract and the item's spec, never by
//! guesses at its members ([`check_json`]): a `tile_map@1` is read as the
//! one shape its contract says, its size the spec's and its cells tiles of
//! the tile set it links (that set's own spec, [`tiles_of`]); a `values@1`
//! holds only the item's fields, each as its schema takes it. Any part's
//! file, JSON or media, is measured and held to its contract the same way
//! ([`check_file`]).

use serde_json::{Value, json};

use panel_spec::contract::{
    self, Contract, ContractError, FileFacts, Linked, image, tile_map, tile_sheet::SheetSpec,
};

use super::PartSpec;
use crate::item::{ItemKey, ItemRecord};
use crate::kind::KindCatalog;

/// How an item is looked up by its key.
pub type Lookup<'a> = &'a dyn Fn(&ItemKey) -> Option<ItemRecord>;

/// The lookup of a check whose part links no other item (a sprite's: its
/// index and pictures name nothing beyond the slot): nothing is found, so
/// a map checked with it has its cells' names unchecked.
pub fn unlinked(_: &ItemKey) -> Option<ItemRecord> {
    None
}

/// `bytes`, a JSON part held to `spec`, checked: a short result when it
/// holds to its contract, else every problem. `tiles` are the names of
/// the tiles a map's linked set has, `None` when it links none; `fields`
/// the item's kind's fields schema, for a values file. `None` for a part
/// whose contract is not written as JSON.
pub fn check_json(
    spec: &PartSpec,
    bytes: &[u8],
    tiles: Option<&[String]>,
    fields: Option<&Value>,
) -> Option<Result<String, Vec<ContractError>>> {
    let contract = spec.contract.contract;
    if !contract.is_json() {
        return None;
    }
    let doc: Value = match serde_json::from_slice(bytes) {
        Ok(doc) => doc,
        Err(error) => {
            let error = ContractError::new("", "JSON", error.to_string())
                .fix("write the part as one JSON value");
            return Some(Err(vec![error]));
        }
    };
    let linked = Linked {
        tiles: tiles.map(<[String]>::to_vec),
        fields: fields.cloned(),
        sheet: None,
    };
    if contract == Contract::TileMap {
        return Some(
            tile_map::TileMap::read(&doc, &spec.spec, &linked).map(|read| {
                format!(
                    "{}x{} cells, {} placed",
                    read.width,
                    read.height,
                    read.entities.len()
                )
            }),
        );
    }
    let errors = contract::check(
        spec.contract,
        &spec.spec,
        &FileFacts::Json(doc.clone()),
        &linked,
    );
    Some(match errors.is_empty() {
        true => Ok(format!(
            "{} values",
            doc.as_object().map_or(0, serde_json::Map::len)
        )),
        false => Err(errors),
    })
}

/// The tile sheet `record`'s map, held to `map`, draws from: the item its
/// ref `map.tileset` links to, by its id, and that item's sheet spec.
/// `None` when it links none, or the linked item's spec isn't complete.
pub fn tiles_of(
    catalog: &KindCatalog,
    record: &ItemRecord,
    map: &tile_map::MapSpec,
    load: Lookup<'_>,
) -> Option<(String, SheetSpec)> {
    let link = record.refs.iter().find(|link| link.name == map.tileset)?;
    let set = load(&ItemKey {
        kind: link.kind.clone(),
        id: link.id.clone(),
    })?;
    let def = catalog.get(set.kind.as_str())?;
    let slot = def
        .parts
        .iter()
        .find(|slot| slot.holds(Contract::TileSheet))?;
    let sheet = catalog
        .part_spec(set.kind.as_str(), &slot.name, &set.fields)
        .and_then(Result::ok)
        .and_then(|spec| spec.sheet());
    sheet.map(|sheet| (set.id.0.clone(), sheet))
}

/// `bytes` as `record`'s part `slot`, checked by its contract and its spec
/// ([`check_json`]), linked items found with `load`; `None` when that is no
/// JSON part. A JSON part whose spec isn't complete is the spec's problems.
pub fn check_part(
    catalog: &KindCatalog,
    record: &ItemRecord,
    slot: &str,
    bytes: &[u8],
    load: Lookup<'_>,
) -> Option<Result<String, Vec<ContractError>>> {
    let kind = record.kind.as_str();
    let spec = match catalog.part_spec(kind, slot, &record.fields)? {
        Ok(spec) => spec,
        Err(errors) => {
            let json = catalog
                .slot(kind, slot)
                .and_then(|part| part.contract)
                .is_some_and(|c| c.contract.is_json());
            return json.then_some(Err(errors));
        }
    };
    let tiles = spec
        .map()
        .and_then(|map| tiles_of(catalog, record, &map, load))
        .map(|(_, sheet)| sheet.names());
    let fields = catalog.get(kind).and_then(|def| def.fields.as_ref());
    check_json(&spec, bytes, tiles.as_deref(), fields)
}

/// What `bytes`, a file of the type `mime` handed to `record`'s part
/// `slot`, is ([`crate::measure::facts`]), once it holds to the part's
/// contract and spec ([`contract::check`]), else every problem: the one
/// check landing, a proposal, the gap review and an agent's own check share,
/// so each says the same of the same file. `sheet` is the measured size of
/// the sheet a sprite's index places its frames in, when the caller has
/// it. `None` for a part that names no contract. A spec that isn't complete
/// is its problems: the part can't be checked, so it can't be made.
pub fn check_file(
    catalog: &KindCatalog,
    record: &ItemRecord,
    slot: &str,
    (bytes, mime): (&[u8], &str),
    sheet: Option<(u32, u32)>,
    load: Lookup<'_>,
) -> Option<Result<FileFacts, Vec<ContractError>>> {
    let measure = || crate::measure::facts(bytes, mime);
    check_measured(catalog, record, slot, measure, sheet, load)
}

/// [`check_file`] of a file whose facts `measure` gives, asked for only
/// once the part's spec is complete: what a reader that keeps the facts
/// it measured by content ([`crate::measure::kept`]) checks with, so it
/// holds the file to its contract exactly as landing does.
pub fn check_measured(
    catalog: &KindCatalog,
    record: &ItemRecord,
    slot: &str,
    measure: impl FnOnce() -> Result<FileFacts, String>,
    sheet: Option<(u32, u32)>,
    load: Lookup<'_>,
) -> Option<Result<FileFacts, Vec<ContractError>>> {
    let kind = record.kind.as_str();
    let spec = match catalog.part_spec(kind, slot, &record.fields)? {
        Ok(spec) => spec,
        Err(errors) => return Some(Err(errors)),
    };
    let facts = match measure() {
        Ok(facts) => facts,
        Err(why) => {
            let error = ContractError::new(
                "",
                format!("a file {} takes, readable as one", spec.contract),
                why,
            )
            .fix("hand the part a whole file of a type its contract takes");
            return Some(Err(vec![error]));
        }
    };
    let tiles = spec
        .map()
        .and_then(|map| tiles_of(catalog, record, &map, load))
        .map(|(_, sheet)| sheet.names());
    let linked = Linked {
        tiles,
        fields: catalog.get(kind).and_then(|def| def.fields.clone()),
        sheet,
    };
    let errors = contract::check(spec.contract, &spec.spec, &facts, &linked);
    Some(match errors.is_empty() {
        true => Ok(facts),
        false => Err(errors),
    })
}

/// The set of pictures `record`'s part `slot` holds, once it holds to the
/// pieces its spec names ([`contract::check`] of [`FileFacts::Pieces`],
/// each file a piece by its name, [`panel_spec::contract::image::piece_name`]):
/// the files of `record`'s part and `more`, files about to be kept. A piece
/// with no picture or a picture of none is a problem, the one landing, the
/// gap review and a proposal share. `None` for a part that does not keep
/// many pictures. A spec that isn't complete is its problems.
pub fn check_pieces(
    catalog: &KindCatalog,
    record: &ItemRecord,
    slot: &str,
    more: &[&str],
) -> Option<Result<FileFacts, Vec<ContractError>>> {
    let kind = record.kind.as_str();
    let image = catalog
        .slot(kind, slot)
        .is_some_and(|part| part.many && part.holds(Contract::Image));
    let spec = catalog.part_spec(kind, slot, &record.fields);
    spec.filter(|_| image).map(|spec| {
        let spec = spec?;
        let held = record
            .parts
            .iter()
            .filter(|part| part.slot == slot)
            .map(|part| part.path.as_str());
        let names = held
            .chain(more.iter().copied())
            .map(|path| image::piece_name(&record.id.0, path))
            .collect();
        let facts = FileFacts::Pieces(names);
        let errors = contract::check(spec.contract, &spec.spec, &facts, &Linked::default());
        match errors.is_empty() {
            true => Ok(facts),
            false => Err(errors),
        }
    })
}

/// What whoever makes or writes `record`'s part `slot` is told of it, as
/// one JSON object: its contract, its spec, its file's schema and, for a
/// map, the tile set it draws from (its item id and its tiles by name, in
/// order). `Err` with the spec's problems when it isn't complete; `None`
/// when the part names no contract.
pub fn part_context(
    catalog: &KindCatalog,
    record: &ItemRecord,
    slot: &str,
    load: Lookup<'_>,
) -> Option<Result<Value, Vec<ContractError>>> {
    let spec = match catalog.part_spec(record.kind.as_str(), slot, &record.fields)? {
        Ok(spec) => spec,
        Err(errors) => return Some(Err(errors)),
    };
    let mut context = contract::context(spec.contract, slot, &spec.spec);
    if let Some(map) = spec.map() {
        context["tileset"] = match tiles_of(catalog, record, &map, load) {
            Some((id, sheet)) => json!({"item": id, "tiles": sheet.names()}),
            None => Value::Null,
        };
        // What a map laid out now is held to beyond its contract, said
        // before it is made ([`review_made`]).
        let rules = tile_map::rules(&map);
        if !rules.is_empty() {
            context["rules"] = json!(rules);
        }
    }
    Some(Ok(context))
}

/// What a part an agent just made, which holds to its contract, is found
/// to lack of what its spec asks of one made now, and what is only said
/// of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Made {
    /// What it lacks: its agent is sent these to put right.
    pub lacks: Vec<ContractError>,
    /// What is said of it and nothing more.
    pub notes: Vec<String>,
}

/// `facts`, a file that holds to the contract of `record`'s part `slot`,
/// held to what its spec asks of a part an agent makes now and no
/// contract says ([`tile_map::review`]): a map as full as its `fill`
/// says, every kind of entity placed, each where its kind stands. The
/// tiles of its linked set (found with `load`) that it never uses are
/// said. Nothing for any other part, and nothing of this is asked of a
/// file a person edits: only whoever lands what an agent made asks.
pub fn review_made(
    catalog: &KindCatalog,
    record: &ItemRecord,
    slot: &str,
    facts: &FileFacts,
    load: Lookup<'_>,
) -> Made {
    let spec = catalog.part_spec(record.kind.as_str(), slot, &record.fields);
    let spec = spec.and_then(Result::ok).and_then(|spec| spec.map());
    let doc = match facts {
        FileFacts::Json(doc) => Some(doc),
        _ => None,
    };
    let read = doc.and_then(|doc| serde_json::from_value::<tile_map::TileMap>(doc.clone()).ok());
    let Some((spec, map)) = spec.zip(read) else {
        return Made::default();
    };
    let unused = tiles_of(catalog, record, &spec, load)
        .map(|(_, sheet)| tile_map::unused(&map, &sheet.names()))
        .unwrap_or_default();
    let notes = match unused.as_slice() {
        [] => Vec::new(),
        [one] => vec![format!("One tile of its tile set is not used: {one}.")],
        many => vec![format!(
            "{} tiles of its tile set are not used: {}.",
            many.len(),
            many.join(", ")
        )],
    };
    Made {
        lacks: tile_map::review(&map, &spec),
        notes,
    }
}

#[cfg(test)]
mod tests;
