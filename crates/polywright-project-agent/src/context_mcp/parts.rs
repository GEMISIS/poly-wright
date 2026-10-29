//! Parts by their contracts, over MCP: what a run is told of a part it
//! makes (`describe_part`), and the check a JSON part's file passes before
//! a slot is pointed at it (`propose_set_asset`).
//!
//! A run that writes a level's map reads `describe_part` first: the map's
//! contract, its spec (its size, its entity kinds), its file's JSON Schema
//! and the tiles of the tile set it is drawn from, by name. When it points
//! the slot at the file it wrote, the file is checked against all of it
//! ([`polywright_core::kind::contracts::files::check_part`]); a file that
//! breaks it is refused with each problem (where, what was expected, what
//! was there, how to fix it), for the run to fix and propose again.

use panel_spec::contract::ContractError;
use panel_spec::error::{ErrorCode, PanelError};
use polywright_context::item::{ItemKey, ItemRecord};
use polywright_core::kind::contracts::files;
use serde_json::Value;

use super::{Run, answered, failed, item_arg, string};

/// `key`'s record as the store has it, else a new item of its kind with
/// no fields (one the run proposes to make).
fn record_of(run: &Run, key: &str) -> Result<ItemRecord, PanelError> {
    let parsed = ItemKey::parse(key)
        .map_err(|message| PanelError::new(ErrorCode::BindingUnresolvable, message))?;
    let found = run.store.backend().load_item(&parsed).map_err(failed)?;
    Ok(found.unwrap_or_else(|| ItemRecord::new(parsed.kind, parsed.id)))
}

/// `key`'s item, as the store has it.
fn lookup(run: &Run, key: &ItemKey) -> Option<ItemRecord> {
    run.store.backend().load_item(key).ok().flatten()
}

/// `errors` as one refusal: every problem on a line, the first's expected
/// and actual, and each fix as a suggestion.
fn refusal(what: &str, errors: &[ContractError]) -> PanelError {
    let mut error = PanelError::new(
        ErrorCode::SchemaViolation,
        format!("{what}:\n{}", panel_spec::contract::lines(errors)),
    );
    if let Some(first) = errors.first() {
        error.expected = Some(first.expected.clone());
        error.actual = Some(first.actual.clone());
    }
    error.suggestions = errors
        .iter()
        .filter(|e| !e.fix.is_empty())
        .map(|e| e.fix.clone())
        .collect();
    error
}

/// describe_part: the contract `item`'s part `slot` holds to, its spec,
/// its file's schema and, for a map, its tile set's tiles.
pub(super) fn describe_part(run: &Run, args: &Value) -> Result<Value, PanelError> {
    let key = item_arg(args)?;
    let slot = string(args, "slot")?;
    let record = record_of(run, &key)?;
    let catalog = run.store.catalog().map_err(failed)?;
    match files::part_context(&catalog, &record, &slot, &|key| lookup(run, key)) {
        Some(Ok(context)) => Ok(answered(context)),
        Some(Err(errors)) => Err(refusal(
            &format!("{key}'s {slot} spec isn't complete, so it can't be made yet"),
            &errors,
        )),
        None => Err(PanelError::new(
            ErrorCode::BindingUnresolvable,
            format!("{key} has no part {slot:?} that names a contract"),
        )),
    }
}

/// Whether the file the run wrote at `path` (`bytes`) holds to the
/// contract of `item`'s part `slot`: nothing to check for a part that is
/// not JSON, else each problem refused.
pub(super) fn holds_contract(
    run: &Run,
    (item, slot): (&str, &str),
    bytes: &[u8],
) -> Result<(), PanelError> {
    let record = record_of(run, item)?;
    let catalog = run.store.catalog().map_err(failed)?;
    match files::check_part(&catalog, &record, slot, bytes, &|key| lookup(run, key)) {
        Some(Err(errors)) => Err(refusal(
            &format!("the file breaks the contract of {item}'s {slot}; fix it and propose again"),
            &errors,
        )),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
