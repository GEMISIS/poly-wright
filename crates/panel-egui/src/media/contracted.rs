//! A part's contract, as a media view reads it: the item's
//! [`SliceSpec`] of the part's slot, which the host fills for every slot
//! of its kind that names a contract ([`SliceItem::specs`]). A view reads
//! a part by its contract and nothing else: a part that names none, or
//! another, or whose spec isn't complete, is a problem the view shows,
//! never a shape it guesses.

use panel_spec::contract::{Contract, ContractError, ContractRef, FileFacts};
use panel_spec::slice::{SliceItem, SliceSpec, split_slot};
use serde_json::Value;

/// The slot of `item` whose part holds to `contract`, the first by name,
/// and its spec.
pub fn slot_holding(item: &SliceItem, contract: Contract) -> Option<(&str, &SliceSpec)> {
    item.specs
        .iter()
        .find(|(_, spec)| spec.contract.contract == contract)
        .map(|(slot, spec)| (slot.as_str(), spec))
}

/// The resolved spec of the part at `address` (`slot` or `slot#n`) of
/// `item`, which must hold to `contract`; else what is wrong: it names no
/// contract, another, or its spec isn't complete (its problems).
pub fn spec_of<'a>(
    item: &'a SliceItem,
    address: &str,
    contract: Contract,
) -> Result<&'a Value, Vec<ContractError>> {
    let (slot, _) = split_slot(address);
    let want = ContractRef::current(contract);
    let Some(found) = item.specs.get(slot) else {
        return Err(vec![
            ContractError::new(
                "",
                format!("a part that holds to {want}"),
                format!("{slot}, which names no contract"),
            )
            .fix(format!(
                "give the {slot} part of its kind the contract {want}"
            )),
        ]);
    };
    complete(found, want)
}

/// `found`'s spec, when it is a complete spec of `want`.
pub fn complete(found: &SliceSpec, want: ContractRef) -> Result<&Value, Vec<ContractError>> {
    if found.contract.contract != want.contract {
        return Err(vec![
            ContractError::new(
                "",
                format!("a part that holds to {want}"),
                format!("one that holds to {}", found.contract),
            )
            .fix(format!("show it in a view of {}", found.contract)),
        ]);
    }
    if !found.problems.is_empty() {
        return Err(found.problems.clone());
    }
    match found.spec {
        Value::Null => Err(vec![
            ContractError::new("", format!("a complete {want} spec"), "none")
                .fix("give the part's spec its parameters"),
        ]),
        ref spec => Ok(spec),
    }
}

/// What the host knows of a picture it holds, for
/// [`panel_spec::contract::check`]: its
/// `size`, and that it hands pictures over as RGBA, with an alpha channel.
pub fn sized([width, height]: [u32; 2]) -> FileFacts {
    FileFacts::Image {
        width,
        height,
        alpha: true,
    }
}

/// An item's id, what a part refers to it by: its key past its kind
/// (`tile-set/pond` is `pond`).
pub fn id_of(key: &str) -> &str {
    key.split_once('/').map_or(key, |(_, id)| id)
}

#[cfg(test)]
mod tests;
