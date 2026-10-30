//! Parts by their contracts, over MCP: what a run is told of a part it
//! makes (`describe_part`), and the check a part's file passes before a
//! slot is pointed at it (`propose_set_asset`).
//!
//! A run that writes a level's map reads `describe_part` first: the map's
//! contract, its spec (its size, its entity kinds), its file's JSON Schema
//! and the tiles of the tile set it is drawn from, by name. When it points
//! the slot at the file it wrote, the file is measured and checked against
//! all of it ([`files::check_file`], the check landing and the gap review
//! make too); a file that breaks it, a picture of the wrong size or a
//! track of the wrong length as much as a map naming a tile its set lacks,
//! is refused with each problem (where, what was expected, what was there,
//! how to fix it), for the run to fix and propose again. A tile sheet is
//! never proposed whole: PolyWright packs it from its tiles, each drawn
//! alone, so pointing a sheet slot at a file is refused as landing refuses
//! a sheet handed back.

use leviath_core::mime::MimeRegistry;
use panel_spec::contract::{Contract, ContractError, FileFacts, media};
use panel_spec::error::{ErrorCode, PanelError};
use panel_spec::path::ProjectPath;
use polywright_context::item::{ItemKey, ItemRecord, PartRef};
use polywright_context::kind::project_registry;
use polywright_context::measure;
use polywright_core::kind::contracts::files;
use serde_json::{Value, json};

use super::{Run, answered, args, failed, item_arg, string};
use crate::made_desk::{self, MADE_POLL};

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

/// check_made: the file `made` the run's own media stage made, measured
/// and held to the contract of `item`'s part `slot`, as landing will hold
/// it: what it is, every problem, and what can't be measured (a loop is
/// heard, not measured). The file comes through the run's made desk
/// ([`made_desk::ask`]), within `wait`.
pub(super) fn check_made(
    run: &Run,
    args: &Value,
    wait: std::time::Duration,
) -> Result<Value, PanelError> {
    let args::CheckMade { made, item, slot } = args::parse(args)?;
    let catalog = run.store.catalog().map_err(failed)?;
    let record = record_of(run, &item)?;
    let spec = catalog
        .part_spec(record.kind.as_str(), &slot, &record.fields)
        .ok_or_else(|| {
            PanelError::new(
                ErrorCode::BindingUnresolvable,
                format!("{item} has no part {slot:?} that names a contract"),
            )
        })?;
    let spec = spec.map_err(|errors| {
        refusal(
            &format!("{item}'s {slot} spec isn't complete, so nothing can be held to it"),
            &errors,
        )
    })?;
    let bytes = made_desk::ask(run.staged.dir(), &made, wait, MADE_POLL)
        .map_err(|why| PanelError::new(ErrorCode::AssetUnavailable, why))?;
    let at = ProjectPath::new(&made)
        .unwrap_or_else(|_| ProjectPath::new("made.bin").expect("a file name"));
    let mime = PartRef::detect(&slot, at, bytes.clone(), &registry(run))
        .blob
        .mime_type;
    let load = |key: &ItemKey| lookup(run, key);
    let file = (bytes.as_slice(), mime.as_str());
    // What the file is, whether or not it holds: the agent sees the length
    // it made beside the length asked for.
    let facts = measure::facts(bytes.as_slice(), mime.as_str()).ok();
    let errors = match files::check_file(&catalog, &record, &slot, file, None, &load) {
        Some(Err(errors)) => errors,
        _ => Vec::new(),
    };
    let measured = match &facts {
        Some(FileFacts::Image {
            width,
            height,
            alpha,
        }) => {
            json!({"width": width, "height": height, "alpha": alpha})
        }
        Some(FileFacts::Audio {
            seconds,
            channels,
            sample_rate,
        }) => {
            json!({"seconds": seconds, "channels": channels, "sample_rate": sample_rate})
        }
        Some(FileFacts::Video {
            width,
            height,
            seconds,
        }) => {
            json!({"width": width, "height": height, "seconds": seconds})
        }
        _ => Value::Null,
    };
    let looping = spec.contract.contract == Contract::Audio && spec.spec["loop"] == true;
    let unmeasured = looping.then(|| {
        json!({"loop": format!(
            "not measured: the spec says it loops, and whether its end meets its start is \
             heard, not measured; listen, and if it doesn't, report this finding: {}",
            serde_json::to_string(&media::not_a_loop()).expect("an error is JSON")
        )})
    });
    Ok(answered(json!({
        "made": made,
        "contract": spec.contract.to_string(),
        "mime": mime.as_str(),
        "is": facts.as_ref().map(FileFacts::describe),
        "measured": measured,
        "holds": errors.is_empty(),
        "errors": errors,
        "unmeasured": unmeasured,
    })))
}

/// The project's mime types, as the run's store has them, the built-in
/// ones alone when its rows don't load.
fn registry(run: &Run) -> MimeRegistry {
    let builtin = MimeRegistry::builtin();
    let rows = run.store.backend().load_mime_rows().ok();
    rows.and_then(|rows| project_registry(&builtin, &rows).ok())
        .unwrap_or(builtin)
}

/// Whether the file the run wrote at `path` (`bytes`) holds to the
/// contract of `item`'s part `slot`, measured as what its bytes are:
/// nothing to check for a part with no contract, a sheet refused whole,
/// else each problem refused.
pub(super) fn holds_contract(
    run: &Run,
    (item, slot): (&str, &str),
    (path, bytes): (&str, &[u8]),
) -> Result<(), PanelError> {
    let catalog = run.store.catalog().map_err(failed)?;
    let record = record_of(run, item)?;
    let sheet = catalog
        .slot(record.kind.as_str(), slot)
        .is_some_and(|slot| slot.holds(Contract::TileSheet));
    if sheet {
        return Err(PanelError::new(
            ErrorCode::OutOfScope,
            format!(
                "{item}'s {slot} is a tile sheet, which PolyWright packs from its tiles, each \
                 drawn alone: a whole sheet is never pointed at"
            ),
        ));
    }
    let at = ProjectPath::new(path)
        .map_err(|error| PanelError::new(ErrorCode::SchemaViolation, error.to_string()))?;
    let part = PartRef::detect(slot, at, bytes.to_vec(), &registry(run));
    let mime = part.blob.mime_type.as_str();
    let load = |key: &ItemKey| lookup(run, key);
    match files::check_file(&catalog, &record, slot, (bytes, mime), None, &load) {
        Some(Err(errors)) => Err(refusal(
            &format!("the file breaks the contract of {item}'s {slot}; fix it and propose again"),
            &errors,
        )),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
