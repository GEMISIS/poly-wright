//! A sound or video that landed, against the length its item asks for.
//!
//! Live run 9's track asked for 20 seconds (its `duration` field, and the
//! task's words), and its music model made 30.7: a clip model makes the
//! length it makes, whatever the brief says. Landing never rewrites the
//! user's field to fit the file; it measures each sound or video part it
//! lands ([`crate::panel_host::track::length_ms`]) and, when the item has
//! a length field (a number in seconds, `unit:seconds`, or milliseconds,
//! `unit:ms`) the file is off by more than [`SLACK_MS`] or [`SLACK_SHARE`]
//! of, says so in the task's notes: the user decides which to change.

use std::path::Path;

use polywright_core::item::{ItemRecord, PartRef};
use polywright_core::kind::KindCatalog;
use serde_json::Value;

/// How far, in milliseconds, a file may run from its item's length and
/// still match it.
const SLACK_MS: f64 = 1000.0;

/// How far, as a share of its item's length, a file may run from it and
/// still match it.
const SLACK_SHARE: f64 = 0.05;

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
    let unit = |field: &Value| match field.get("format").and_then(Value::as_str) {
        Some("unit:seconds" | "unit:s") => Some(1000.0),
        Some("unit:ms") => Some(1.0),
        _ => None,
    };
    properties
        .into_iter()
        .flatten()
        .filter_map(|(name, field)| unit(field).map(|ms| (name.clone(), ms)))
        .collect()
}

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
    let fields = length_fields(catalog, item);
    let asked: Vec<(String, f64, f64)> = fields
        .into_iter()
        .filter_map(|(name, unit)| {
            let wanted = item.fields.get(&name)?.as_f64()?;
            Some((name, wanted, unit))
        })
        .collect();
    let (name, wanted, unit) = asked.into_iter().next()?;
    let runs = crate::panel_host::track::length_ms(&dir.join(part.path.as_str()))? as f64;
    let off = (runs - wanted * unit).abs();
    if off <= SLACK_MS.max(wanted * unit * SLACK_SHARE) {
        return None;
    }
    let (runs, unit_word) = match unit == 1.0 {
        true => (format!("{runs:.0}"), "ms"),
        false => (format!("{:.1}", runs / unit), "s"),
    };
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
