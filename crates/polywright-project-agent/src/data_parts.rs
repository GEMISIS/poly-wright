//! Data parts: the JSON an item keeps as one of its parts, such as a
//! level's tile map, must hold what the part is for.
//!
//! A tile map that says only its size (`{"tile_size":16,"width":20,
//! "height":11}`) is a file, so it passes for a part that was made; but
//! no panel can draw it and no game can load it. So each JSON part is
//! checked for content ([`check`]): a part laid out on a grid (its name or
//! description says tile, map, grid, layout, cell or board: [`is_grid`])
//! must have its rows of cells where a tile map reads them (the whole
//! value, or its first member of [`GRID_MEMBERS`], or a layer's `data`),
//! every cell its size says it has; any other JSON part must not be empty.
//! The result is short, like a media piece's count: `220 cells`, or a
//! problem said after the part, `level/pond-hop's tilemap has no cells`.
//!
//! The check runs where a data part is made and where it is reviewed:
//!
//! - **The slice plan** ([`Service::real_data`]): a part the slice
//!   planner wrote as a stub is never saved as one; it becomes a piece for
//!   the agent that makes that part (the level designer), held to every
//!   cell filled, or, with none, a part the slice's code writes
//!   ([`crate::slice_build::Service::laid_out_parts`]).
//! - **save_item** ([`crate::item_tools`]): a stub text part is refused,
//!   with the problem.
//! - **The gap review** ([`crate::gaps`]): a stub part is a gap.
//! - **The setup's summary** ([`crate::setup_summary`]): each of the
//!   slice's data parts, with its result.

use polywright_backend::tools::{SaveItemArgs, SliceMedia, SlicePlanned};
use polywright_core::item::ItemRecord;
use polywright_core::kind::{KindCatalog, KindRef, PartSlot};
use serde_json::Value;

use crate::service::Service;

/// The members of a JSON part a tile map reads its rows from, first found
/// first, as `view.tile_grid` reads them.
pub(crate) const GRID_MEMBERS: [&str; 6] = ["cells", "tiles", "grid", "rows", "layout", "map"];

/// The words that say a part is laid out on a grid.
const GRID_WORDS: [&str; 7] = ["tile", "tilemap", "map", "grid", "layout", "cell", "board"];

/// What a piece that lays out a data part is held to: every cell there,
/// an empty one as the map's empty cell ([`panel_spec::tiles`]), so "filled"
/// is never read as "no empty cell".
pub(crate) const EVERY_CELL: &str = "every cell written, an empty one as `null`";

/// What a slice's piece that makes a data part is told, instead of the
/// cheap-media hint: data is small already, so it is made whole.
pub(crate) const WHOLE_DATA: &str = "This is the project's first working slice: keep it \
    small, but write the part whole, in the JSON it takes: a grid with every cell written, \
    an empty one as `null`, never only its size.";

/// Whether a part taking `accepts` keeps JSON.
pub(crate) fn is_json(accepts: &[String]) -> bool {
    accepts
        .iter()
        .any(|mime| mime == "application/json" || mime.ends_with("+json"))
}

/// Whether `slot` is laid out on a grid, by its name and description.
pub(crate) fn is_grid(slot: &PartSlot) -> bool {
    [&slot.name, &slot.description]
        .into_iter()
        .flat_map(|text| text.split(|c: char| !c.is_ascii_alphanumeric()))
        .map(str::to_ascii_lowercase)
        .any(|word| GRID_WORDS.contains(&word.trim_end_matches('s')))
}

/// The rows of cells in `doc`: the whole of a list, else its first member
/// of [`GRID_MEMBERS`] that is a list, else the first of its `layers` with
/// a list of `data` (or of those members). With the size the rows (or
/// their layer) say they have, when they say both a width and a height.
fn rows(doc: &Value) -> Option<(&[Value], Option<u64>)> {
    let size = |of: &Value| Some(of.get("width")?.as_u64()? * of.get("height")?.as_u64()?);
    if let Some(rows) = doc.as_array() {
        return Some((rows, None));
    }
    if let Some(rows) = member(doc) {
        return Some((rows, size(doc)));
    }
    let layers = doc.get("layers")?.as_array()?;
    layers
        .iter()
        .find_map(|layer| member(layer).map(|rows| (rows, size(layer).or(size(doc)))))
}

/// The rows of cells in `doc`, as [`check`] finds them.
pub(crate) fn grid_rows(doc: &Value) -> Option<&[Value]> {
    rows(doc).map(|(rows, _)| rows)
}

/// The first of [`GRID_MEMBERS`] (or `data`) of `of` that is a list.
fn member(of: &Value) -> Option<&[Value]> {
    let mut names = GRID_MEMBERS.iter().chain(&["data"]);
    names.find_map(|name| of.get(name)?.as_array().map(Vec::as_slice))
}

/// How many cells `rows` has: a row of a list its entries, a row of text
/// its characters, and a row that is one cell (a flat list) one.
fn cells(rows: &[Value]) -> u64 {
    let count = |row: &Value| match row {
        Value::Array(cells) => cells.len(),
        Value::String(text) => text.chars().count(),
        _ => 1,
    };
    rows.iter().map(count).sum::<usize>() as u64
}

/// The check on `content`, a JSON part laid out on a grid when `grid`: a
/// short result when it holds what it is for, else the problem, said
/// after the part (`has no cells`).
pub(crate) fn check(content: &[u8], grid: bool) -> Result<String, String> {
    let doc: Value =
        serde_json::from_slice(content).map_err(|error| format!("isn't JSON ({error})"))?;
    if !grid {
        let empty = match &doc {
            Value::Null => true,
            Value::String(text) => text.trim().is_empty(),
            Value::Array(values) => values.is_empty(),
            Value::Object(members) => members.is_empty(),
            _ => false,
        };
        return match empty {
            true => Err("is empty".to_string()),
            false => Ok("has content".to_string()),
        };
    }
    let (count, size) = rows(&doc).map_or((0, None), |(rows, size)| (cells(rows), size));
    match (count, size) {
        (0, _) => Err("has no cells".to_string()),
        (count, Some(size)) if count < size => Err(format!("has {count} of its {size} cells")),
        (count, _) => Ok(format!("{count} cells")),
    }
}

/// The check on `content` as `kind`'s part `slot` in `catalog`; `None`
/// when that is no JSON part.
pub(crate) fn check_part(
    catalog: &KindCatalog,
    (kind, slot): (&str, &str),
    content: &[u8],
) -> Option<Result<String, String>> {
    let part = catalog
        .slot(kind, slot)
        .filter(|part| is_json(&part.accepts))?;
    Some(check(content, is_grid(part)))
}

/// What `item` saves as a stub data part, when it does: its text's slot
/// and the problem.
fn stub(catalog: &KindCatalog, item: &SaveItemArgs) -> Option<(String, String)> {
    let text = item.text.as_ref()?;
    let checked = check_part(catalog, (&item.kind, &text.slot), text.content.as_bytes())?;
    checked.err().map(|problem| (text.slot.clone(), problem))
}

/// Whether `made`, what an agent produces, takes `kind`'s part `slot`:
/// that slot, or every slot of the kind.
fn makes(made: &[KindRef], (kind, slot): (&str, &str)) -> bool {
    made.iter().any(|named| {
        named.kind.as_str() == kind && named.slot.as_deref().is_none_or(|named| named == slot)
    })
}

/// The problems of the JSON parts of `record` in `catalog`, read from the
/// project at `root`: `level/pond-hop's tilemap has no cells`, a line
/// each. A part whose file can't be read is not checked: the gap review
/// says when a part has no file.
pub(crate) fn stubs(
    catalog: &KindCatalog,
    root: &std::path::Path,
    record: &ItemRecord,
) -> Vec<String> {
    let key = record.key();
    record
        .parts
        .iter()
        .filter_map(|part| {
            let content = std::fs::read(root.join(part.path.as_str())).ok()?;
            let checked = check_part(catalog, (record.kind.as_str(), &part.slot), &content)?;
            checked
                .err()
                .map(|problem| format!("{key}'s {} {problem}", part.slot))
        })
        .collect()
}

impl Service {
    /// `plan` with each data part its planner wrote as a stub taken off its
    /// item, so it is never saved as one: it is a piece for the agent that
    /// makes that part (saved, or still being set up), to lay out whole;
    /// with none, the slice's code writes it, at the path its kind keeps
    /// it ([`Self::laid_out_parts`]).
    pub(crate) fn real_data(&self, mut plan: SlicePlanned) -> SlicePlanned {
        let Ok((catalog, _)) = self.kinds() else {
            return plan;
        };
        let mut makers: Vec<(String, Vec<KindRef>)> = self
            .project_specialists()
            .into_iter()
            .map(|agent| (agent.id, agent.produces))
            .collect();
        let starting = self.state().starting_agents.clone();
        makers.extend(
            starting
                .into_values()
                .map(|agent| (agent.id, agent.produces)),
        );
        for item in &mut plan.items {
            let Some((slot, problem)) = stub(&catalog, item) else {
                continue;
            };
            item.text = None;
            let key = format!("{}/{}", item.kind, item.item);
            let maker = makers
                .iter()
                .find(|(_, made)| makes(made, (&item.kind, &slot)));
            let Some((agent, _)) = maker else {
                continue;
            };
            plan.media.push(SliceMedia {
                item: key.clone(),
                slot: slot.clone(),
                agent: agent.clone(),
                what: format!(
                    "Lay out {key}'s {slot} whole, as the JSON it takes, with {EVERY_CELL} (the \
                     plan's draft {problem})."
                ),
                units: 1,
                states: Vec::new(),
            });
        }
        plan
    }

    /// `plan`'s items with every stub data part taken off ([`stub`]), as
    /// they are saved: a plan kept from before the check never saves one.
    pub(crate) fn without_stubs(&self, items: &[SaveItemArgs]) -> Vec<SaveItemArgs> {
        let catalog = self.kinds().map(|(catalog, _)| catalog).ok();
        items
            .iter()
            .cloned()
            .map(|mut item| {
                if catalog.as_ref().and_then(|c| stub(c, &item)).is_some() {
                    item.text = None;
                }
                item
            })
            .collect()
    }

    /// The data parts of `plan`'s items, as the media count says the media:
    /// each that holds what it is for, with its result (`level/pond-hop
    /// tilemap (220 cells)`), and each that doesn't, with its problem; a
    /// part with no file is the gap review's to say.
    pub(crate) fn slice_data(&self, plan: &SlicePlanned) -> (Vec<String>, Vec<String>) {
        let (mut real, mut held) = (Vec::new(), Vec::new());
        let Ok((catalog, _)) = self.kinds() else {
            return (real, held);
        };
        for planned in &plan.items {
            let key = format!("{}/{}", planned.kind, planned.item);
            let record = polywright_core::item::ItemKey::parse(&key)
                .ok()
                .and_then(|key| self.store.load_item(&key).ok().flatten());
            for part in record.iter().flat_map(|record| &record.parts) {
                let path = self.project.root.join(part.path.as_str());
                let Ok(content) = std::fs::read(path) else {
                    continue;
                };
                let checked = check_part(&catalog, (&planned.kind, &part.slot), &content);
                match checked {
                    Some(Ok(result)) => real.push(format!("{key} {} ({result})", part.slot)),
                    Some(Err(problem)) => held.push(format!("{key}'s {} {problem}", part.slot)),
                    None => {}
                }
            }
        }
        (real, held)
    }

    /// Whether `kind`'s part `slot` keeps JSON data.
    pub(crate) fn data_slot(&self, kind: &str, slot: &str) -> bool {
        let catalog = self.kinds().map(|(catalog, _)| catalog).ok();
        catalog
            .as_ref()
            .and_then(|catalog| catalog.slot(kind, slot))
            .is_some_and(|part| is_json(&part.accepts))
    }
}

#[cfg(test)]
mod tests;
