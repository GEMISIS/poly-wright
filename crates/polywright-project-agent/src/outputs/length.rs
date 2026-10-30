//! A sound or video that landed, against the length its item asks for.
//!
//! Live run 9's track asked for 20 seconds (its `duration` field, and the
//! task's words), and its music model made 30.7: a clip model makes the
//! length it makes, whatever the brief says. Landing never rewrites the
//! user's field to fit the file; it measures each sound or video part it
//! lands ([`measure::facts_of`]) and, when its part's
//! contract asks for a length (an `audio@1` or `video@1` spec's typed
//! `seconds`, the item's or its kind's), or else the item has a length
//! field (a number in seconds, `unit:seconds`, or milliseconds, `unit:ms`),
//! the file is off by more than a second or a twentieth of
//! ([`panel_spec::length::matches`], as a panel's field decides it too),
//! says so in the task's notes: the user decides which to change.

use std::path::Path;

use panel_spec::contract::FileFacts;
use panel_spec::length;
use polywright_context::measure;
use polywright_core::item::{ItemRecord, PartRef};
use polywright_core::kind::KindCatalog;
use serde_json::Value;

/// The fields of `item`'s kind in `catalog` that hold a length, each with
/// how many milliseconds one of its units is: those a number in seconds
/// (`unit:seconds`, `unit:s`) or milliseconds (`unit:ms`).
fn length_fields(catalog: &KindCatalog, item: &ItemRecord) -> Vec<(String, f64)> {
    let fields = catalog
        .get(item.kind.as_str())
        .and_then(|kind| kind.fields.clone());
    let properties = fields
        .as_ref()
        .and_then(|fields| fields.get("properties"))
        .and_then(Value::as_object);
    let unit = |field: &Value| {
        let format = field.get("format").and_then(Value::as_str)?;
        length::unit_ms(format.strip_prefix("unit:")?)
    };
    properties
        .into_iter()
        .flatten()
        .filter_map(|(name, field)| unit(field).map(|ms| (name.clone(), ms)))
        .collect()
}

/// The length `item`'s part `slot` asks for by its contract, typed in
/// seconds (an `audio@1` or `video@1` spec's `seconds`, the item's own or
/// its kind's), as (where it is said, how many, a second in milliseconds);
/// `None` when its contract says no length.
fn contract_length(
    catalog: &KindCatalog,
    item: &ItemRecord,
    slot: &str,
) -> Option<(String, f64, f64)> {
    let def = catalog.get(item.kind.as_str())?;
    let spec = catalog
        .part_spec(item.kind.as_str(), slot, &item.fields)?
        .ok()?;
    let seconds = spec.spec[SECONDS].as_f64()?;
    let field = polywright_core::kind::spec_field(def, slot, SECONDS);
    Some((field, seconds, 1000.0))
}

/// The contract parameter a sound's or a clip's length is.
const SECONDS: &str = "seconds";

/// What to say of `part`, a sound or video just landed on `item` in the
/// copy at `dir`, when it runs off the length one of `item`'s length
/// fields asks for; `None` when it matches, when it is no sound or video,
/// when it can't be measured or when the item asks for no length.
pub(crate) fn mismatch(
    catalog: &KindCatalog,
    item: &ItemRecord,
    part: &PartRef,
    dir: &Path,
) -> Option<String> {
    let mime = part.blob.mime_type.as_str();
    if !(mime.starts_with("audio/") || mime.starts_with("video/")) {
        return None;
    }
    let (name, wanted, unit) = contract_length(catalog, item, &part.slot).or_else(|| {
        let fields = length_fields(catalog, item);
        fields.into_iter().find_map(|(name, unit)| {
            let wanted = item.fields.get(&name)?.as_f64()?;
            Some((name, wanted, unit))
        })
    })?;
    let runs = match measure::facts_of(&dir.join(part.path.as_str()), mime).ok()? {
        FileFacts::Audio { seconds, .. } | FileFacts::Video { seconds, .. } => seconds * 1000.0,
        _ => return None,
    };
    if length::matches(wanted * unit, runs) {
        return None;
    }
    let unit_word = if unit == 1.0 { "ms" } else { "s" };
    let runs = length::in_unit(runs, unit);
    Some(format!(
        "{}'s {} runs {runs} {unit_word}, but its {name} asks for {wanted} {unit_word}. \
         PolyWright kept {name} as it was: make the {} again to match it, or set {name} to \
         {runs}.",
        item.key(),
        part.slot,
        part.slot
    ))
}

#[cfg(test)]
mod tests;
