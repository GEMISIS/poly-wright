//! What landing holds a file to by its part's contract, before anything
//! is made of it: the one check every path shares
//! ([`files::check_file`]), so a file landing refuses is the one a
//! proposal and the gap review refuse, with the same words.

use panel_spec::contract::{Contract, ContractError, FileFacts};
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::contracts::feeds::{self, Reader};
use polywright_core::kind::contracts::files;
use polywright_core::kind::{KindCatalog, PartSlot, PartSpec};

/// Whether `slot` is a tile sheet, which PolyWright packs from its tiles,
/// each drawn alone ([`crate::pieces`]): a whole sheet is never kept, nor
/// changed in place ([`crate::media_edit`]).
pub(crate) fn packed(slot: &PartSlot) -> bool {
    slot.holds(Contract::TileSheet)
}

/// `Err` when `slot` is a tile sheet ([`packed`]): a whole sheet a model
/// drew is refused, whatever its item's spec says (live run 14's 4646x468
/// strip, sliced by every reader into 1536 "tiles").
pub(super) fn sheet_refused(slot: &PartSlot) -> Result<(), String> {
    match packed(slot) {
        true => Err(format!(
            "its {} part is a tile sheet, which PolyWright packs from its tiles, each drawn \
             alone: a whole sheet handed back is never kept",
            slot.name
        )),
        false => Ok(()),
    }
}

/// What `bytes`, of the type `mime`, is once it holds to the contract of
/// `record`'s part `slot` ([`files::check_file`]); `None` for a part with
/// no contract; `Err` with every problem when it breaks it: the file is
/// not kept, the task's notes say why ([`broken`]), and the part's agent
/// is sent them to repair ([`crate::mend`]).
pub(super) fn holds(
    catalog: &KindCatalog,
    record: &ItemRecord,
    slot: &str,
    (bytes, mime): (&[u8], &str),
    load: &dyn Fn(&ItemKey) -> Option<ItemRecord>,
) -> Result<Option<FileFacts>, Vec<ContractError>> {
    match files::check_file(catalog, record, slot, (bytes, mime), None, load) {
        None => Ok(None),
        Some(Ok(facts)) => Ok(Some(facts)),
        Some(Err(errors)) => Err(errors),
    }
}

/// Why a file of `record`'s part `slot` was not kept: it breaks the
/// part's contract, with `errors`, a line each, then who sets each spec
/// value they are held to, and how one is changed ([`feeds::told_of`]):
/// the item's own field, or the kind, for every item.
pub(super) fn broken(
    catalog: &KindCatalog,
    record: &ItemRecord,
    slot: &str,
    errors: &[ContractError],
) -> String {
    let contract = catalog
        .slot(record.kind.as_str(), slot)
        .and_then(|slot| slot.contract)
        .map(|contract| contract.to_string())
        .unwrap_or_default();
    let set_by = feeds::told_of(catalog, record, slot, errors, Reader::Asker);
    let lines: Vec<String> = std::iter::once(panel_spec::contract::lines(errors))
        .chain(set_by)
        .collect();
    format!("it breaks its contract {contract}:\n{}", lines.join("\n"))
}

/// What a sound just landed can't be held to by measure: its spec says
/// it loops, and whether its end meets its start is heard, not measured
/// ([`panel_spec::contract::media::not_a_loop`] is the shape that finding
/// takes when the agent that made it hears it doesn't). `None` for any
/// other part.
pub(super) fn unmeasured(part: &PartSpec, slot: &str) -> Option<String> {
    let loops = part.contract.contract == Contract::Audio && part.spec["loop"] == true;
    loops.then(|| {
        format!(
            "{slot}'s spec says it loops; PolyWright can't hear whether its end meets its \
             start, so the agent that made it checks that."
        )
    })
}

#[cfg(test)]
mod tests;
