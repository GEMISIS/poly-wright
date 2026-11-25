//! Parts by their contracts, over MCP: what a run is told of a part
//! (`describe_part`): its contract, its spec (its size, its entity kinds),
//! its file's JSON Schema and, for a map, the tiles of the tile set it is
//! drawn from, by name.

use panel_spec::contract::ContractError;
use panel_spec::error::{ErrorCode, PanelError};
use polywright_context::Envelope;
use polywright_context::item::{ItemKey, ItemRecord};
use polywright_context::stage::Staged;
use polywright_core::kind::contracts::files;
use serde_json::Value;

use super::{Run, answered, failed, item_arg, string};

/// `key`'s record as the run's staged proposals leave it (an item it
/// proposed, with its fields; a field it proposed changing, changed), as
/// landing will hold its files to it: the store's record with them
/// rehearsed on top ([`polywright_context::store::rehearsed_item`]), else
/// a new item of its kind with no fields.
pub(super) fn record_of(run: &Run, key: &str) -> Result<ItemRecord, PanelError> {
    let parsed = ItemKey::parse(key)
        .map_err(|message| PanelError::new(ErrorCode::BindingUnresolvable, message))?;
    let staged = staged(run)?;
    let files = run.desk.workspace.as_deref();
    let found = run.store.rehearsed_item(files, &staged, &parsed);
    let found = found.map_err(failed)?;
    Ok(found.unwrap_or_else(|| ItemRecord::new(parsed.kind, parsed.id)))
}

/// The run's staged proposals, in the order it made them.
pub(super) fn staged(run: &Run) -> Result<Vec<Envelope>, PanelError> {
    let entries = run.staged.entries().map_err(failed)?;
    let proposals = entries.into_iter().filter_map(|staged| match staged {
        Staged::Proposal { envelope, .. } => Some(*envelope),
        Staged::Record { .. } => None,
    });
    Ok(proposals.collect())
}

/// `key`'s item, as the store has it.
pub(super) fn lookup(run: &Run, key: &ItemKey) -> Option<ItemRecord> {
    run.store.backend().load_item(key).ok().flatten()
}

/// `errors` as one refusal: every problem on a line, the first's expected
/// and actual, and each fix as a suggestion.
fn refusal(what: &str, errors: &[ContractError]) -> PanelError {
    let mut error = PanelError::new(
        ErrorCode::SchemaViolation,
        format!("{what}:\n{}", panel_spec::contract::lines(errors)),
    );
    error.expected = errors.first().map(|first| first.expected.clone());
    error.actual = errors.first().map(|first| first.actual.clone());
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
    let catalog = run.store.catalog().map_err(failed)?;
    let record = record_of(run, &key)?;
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

#[cfg(test)]
mod tests;
