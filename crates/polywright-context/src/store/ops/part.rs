//! Setting one value inside a JSON part's file
//! ([`Mutation::SetPartValue`](panel_spec::slice::Mutation::SetPartValue)),
//! such as one row of a level's tile layout.
//!
//! The file is changed in place: only the bytes of the value at the
//! pointer are replaced, so the rest keeps its order, spacing and
//! comments-free formatting exactly as written (by hand, by an agent, by a
//! game's tools). It is written like a committed working copy, the bytes
//! it replaces kept in the blob cache, so undo puts them back; the part's
//! record takes the new fingerprint. A JSON part has no layers to stage,
//! so there is no working copy: each change is one small, undoable write,
//! as a field's is.

use panel_spec::error::ErrorCode;
use panel_spec::slice::MutationKind;
use serde::de::IgnoredAny;
use serde_json::Value;

use super::super::Refusal;
use super::super::commit::{Plan, Write};
use super::Ctx;
use super::working::{file_bytes, part_of};
use crate::item::PartRef;
use panel_spec::path::ProjectPath;

/// Set the value at `path` in the JSON file of `item`'s part `slot`.
pub(super) fn set_part_value(
    ctx: &Ctx<'_>,
    item: &str,
    slot: &str,
    path: &str,
    value: &Value,
) -> Result<Plan, Refusal> {
    let before = ctx.changeable(item, MutationKind::SetPartValue)?;
    let (at, part) = part_of(ctx.backend, &before, slot, "application/json")?;
    let bytes = file_bytes(ctx.backend, &part)?;
    let after = patched(&bytes, path, value).map_err(|why| {
        Refusal::rejected(
            ErrorCode::SchemaViolation,
            format!("{} ({slot} of {item}) {why}", part.path),
        )
    })?;
    let mut record = ctx.touched(&before);
    record.parts[at] = PartRef::detect(slot, part.path.clone(), after.clone(), &ctx.registry()?);
    super::values::take_values(ctx, &mut record, slot, &after).map_err(|why| {
        Refusal::rejected(
            ErrorCode::SchemaViolation,
            format!("{} would hold values {item} can't take: {why}", part.path),
        )
    })?;
    Ok(Plan::new(vec![
        Write::File {
            path: part.path,
            bytes: after,
        },
        Write::Item(Box::new(record)),
    ]))
}

/// Start `item`'s JSON part `slot`, not made yet, from `value`: its file
/// written where the item's kind lays the slot out (its layout, else the
/// default one), and the part recorded. Refused when the slot is not a
/// JSON part of its kind, when the part is made, or when its file is there
/// already (it is someone's: setting it is [`Mutation::SetAsset`]'s).
/// Undone like any change: the file is taken away and the record put back.
///
/// [`Mutation::SetAsset`]: panel_spec::slice::Mutation::SetAsset
pub(super) fn start_part(
    ctx: &Ctx<'_>,
    item: &str,
    slot: &str,
    value: &Value,
) -> Result<Plan, Refusal> {
    let before = ctx.changeable(item, MutationKind::StartPart)?;
    let kind = before.kind.as_str();
    let rejected = |why: String| Refusal::rejected(ErrorCode::SchemaViolation, why);
    let def = ctx
        .catalog
        .slot(kind, slot)
        .ok_or_else(|| rejected(format!("a {kind} has no part {slot:?}")))?;
    let json = def.accepts.iter().any(|mime| {
        matches!(mime.as_str(), "application/json" | "application/*" | "*/*")
            || mime.ends_with("+json")
    });
    if !json {
        return Err(rejected(format!("{slot} of a {kind} does not keep JSON")));
    }
    if before.parts.iter().any(|part| part.slot == slot) {
        return Err(Refusal::rejected(
            ErrorCode::MutationNotPermitted,
            format!("the {slot} of {item} is made already"),
        ));
    }
    let layout = ctx
        .catalog
        .get(kind)
        .and_then(|def| def.layout.clone())
        .unwrap_or_else(|| crate::kind::Layout::new(kind, crate::kind::DEFAULT_LAYOUT_FILE));
    // Where it goes, when nothing is there (a file there, or one that
    // can't be read, is someone's).
    let free = |path: &ProjectPath| matches!(ctx.backend.read_file(path), Ok(None));
    let placed = layout.path_for(&before.id.0, slot, 1, "json").ok();
    let Some(path) = placed.filter(free) else {
        return Err(Refusal::rejected(
            ErrorCode::MutationNotPermitted,
            format!(
                "the {slot} of {item} has a file where it goes already; point the {slot} at it \
                 instead"
            ),
        ));
    };
    let mut bytes = serde_json::to_vec_pretty(value).unwrap_or_default();
    bytes.push(b'\n');
    let mut record = ctx.touched(&before);
    record.parts.push(PartRef::detect(
        slot,
        path.clone(),
        bytes.clone(),
        &ctx.registry()?,
    ));
    Ok(Plan::new(vec![
        Write::File { path, bytes },
        Write::Item(Box::new(record)),
    ]))
}

/// `bytes`, a JSON text, with the value at `path` replaced by `value`, or
/// why it can't be.
pub(super) fn patched(bytes: &[u8], path: &str, value: &Value) -> Result<Vec<u8>, String> {
    std::str::from_utf8(bytes).map_err(|_| "is not text".to_owned())?;
    let parsed: Value =
        serde_json::from_slice(bytes).map_err(|error| format!("is not JSON: {error}"))?;
    let missing = || format!("has no value at {path:?}");
    parsed.pointer(path).ok_or_else(missing)?;
    let (start, end) = span(bytes, path).ok_or_else(missing)?;
    let mut out = rest(bytes, 0).to_vec();
    out.truncate(start);
    out.extend_from_slice(value.to_string().as_bytes());
    out.extend_from_slice(rest(bytes, end));
    Ok(out)
}

/// The bytes of `text` from `at` on; none past its end.
fn rest(text: &[u8], at: usize) -> &[u8] {
    text.get(at..).unwrap_or_default()
}

/// Where the value at `path` is in the JSON `text`: its first byte and
/// the byte after it.
fn span(text: &[u8], path: &str) -> Option<(usize, usize)> {
    let mut at = skip_space(text, 0);
    for token in path.split('/').skip(1) {
        let token = token.replace("~1", "/").replace("~0", "~");
        at = child(text, at, &token)?;
    }
    Some((at, value_end(text, at)?))
}

/// `at`, past any white space.
fn skip_space(text: &[u8], at: usize) -> usize {
    at + rest(text, at)
        .iter()
        .take_while(|byte| byte.is_ascii_whitespace())
        .count()
}

/// Where the JSON value starting at `at` ends.
fn value_end(text: &[u8], at: usize) -> Option<usize> {
    let mut values = serde_json::Deserializer::from_slice(rest(text, at)).into_iter::<IgnoredAny>();
    values.next()?.ok()?;
    Some(at + values.byte_offset())
}

/// Where the member `token` of the object or array starting at `at`
/// starts.
fn child(text: &[u8], at: usize, token: &str) -> Option<usize> {
    let object = rest(text, at).starts_with(b"{");
    let mut index = 0usize;
    let mut next = at + 1;
    loop {
        let mut start = skip_space(text, next);
        if matches!(rest(text, start).first(), Some(b'}' | b']')) {
            return None;
        }
        let found = if object {
            let end = value_end(text, start)?;
            let key: String =
                serde_json::from_slice(rest(text, start).get(..end - start).unwrap_or_default())
                    .ok()?;
            // Past the colon.
            start = skip_space(text, skip_space(text, end) + 1);
            key == token
        } else {
            token.parse() == Ok(index)
        };
        if found {
            return Some(start);
        }
        // Past the comma.
        next = skip_space(text, value_end(text, start)?) + 1;
        index += 1;
    }
}

#[cfg(test)]
mod started;

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const LAYOUT: &str = r#"{
  "name": "level-1",
  "tile_legend": {".": null, "G": "ground", "a/b": 1},
  "tiles": [
    "....",
    "GG.G"
  ],
  "cells": [[0, 1], [2, 3]]
}
"#;

    fn patch(path: &str, value: Value) -> Result<String, String> {
        patched(LAYOUT.as_bytes(), path, &value).map(|bytes| String::from_utf8(bytes).unwrap())
    }

    #[test]
    fn only_the_value_at_the_pointer_changes() {
        let row = patch("/tiles/1", json!("GGGG")).unwrap();
        assert_eq!(row, LAYOUT.replace("GG.G", "GGGG"));
        let cell = patch("/cells/1/0", json!(null)).unwrap();
        assert_eq!(cell, LAYOUT.replace("[2, 3]", "[null, 3]"));
        let escaped = patch("/tile_legend/a~1b", json!(2)).unwrap();
        assert!(escaped.contains(r#""a/b": 2}"#), "{escaped}");
        assert_eq!(patch("", json!([])).unwrap(), "[]\n");
    }

    #[test]
    fn a_value_that_is_not_there_or_a_file_that_is_not_json_is_refused() {
        assert_eq!(
            patch("/tiles/2", json!("x")).unwrap_err(),
            r#"has no value at "/tiles/2""#
        );
        // A key given twice: the value read is the last, the text's first.
        let twice = br#"{"a": [1], "a": [1, 2]}"#;
        assert!(patched(twice, "/a/1", &json!(0)).is_err());
        assert!(
            patched(b"\xff", "", &json!(1))
                .unwrap_err()
                .contains("not text")
        );
        assert!(
            patched(b"{", "", &json!(1))
                .unwrap_err()
                .contains("not JSON")
        );
    }

    #[test]
    fn spans_are_found_only_where_the_text_holds_them() {
        assert_eq!(span(b"[1, 2]", "/1"), Some((4, 5)));
        assert_eq!(span(b"[1, 2]", "/2"), None);
        assert_eq!(span(b"{}", "/a"), None);
        assert_eq!(span(b"{1: 2}", "/a"), None);
        assert_eq!(span(b"{\"a\" 1}", "/a"), None);
        assert_eq!(span(b"[1 2]", "/1"), None);
        assert_eq!(span(b"[x, 1]", "/1"), None);
        assert_eq!(span(b"{\"a", "/a"), None);
        assert_eq!(span(b"", ""), None);
        assert_eq!(span(b"{\"a\"", "/a"), None);
    }

    #[test]
    fn a_value_in_a_json_part_is_set_in_its_file_and_undone() {
        use panel_spec::slice::{Actor, Mutation};

        use crate::fixture_tests::{character, env, project};
        use crate::item::ItemKey;

        let p = project();
        character(&p.store, "mira", "Mira");
        p.file("levels/mira.json", LAYOUT.as_bytes());
        p.store
            .apply(env(Mutation::SetAsset {
                item: "character/mira".into(),
                slot: "extras".into(),
                path: "levels/mira.json".into(),
            }))
            .unwrap();
        let set = |path: &str, value: Value| {
            p.store.apply(env(Mutation::SetPartValue {
                item: "character/mira".into(),
                slot: "extras".into(),
                path: path.into(),
                value,
            }))
        };
        let applied = set("/tiles/0", json!("G...")).unwrap();
        let file = std::fs::read_to_string(p.root().join("levels/mira.json")).unwrap();
        assert_eq!(file, LAYOUT.replacen("....", "G...", 1));
        let key = ItemKey::parse("character/mira").unwrap();
        let record = p.store.backend().load_item(&key).unwrap().unwrap();
        let part = record
            .parts
            .iter()
            .find(|part| part.slot == "extras")
            .unwrap();
        assert_eq!(
            part.blob.sha256,
            leviath_core::mime::sha256_hex(file.as_bytes())
        );
        // Undo puts the file back as it was.
        p.store
            .undo(applied.seq.unwrap(), Actor::User, false)
            .unwrap();
        let file = std::fs::read_to_string(p.root().join("levels/mira.json")).unwrap();
        assert_eq!(file, LAYOUT);
        // A value that is not there, or a slot with no file, is refused.
        let refused = set("/tiles/9", json!("x")).unwrap_err();
        assert!(
            format!("{refused:?}").contains("has no value"),
            "{refused:?}"
        );
        let none = p.store.apply(env(Mutation::SetPartValue {
            item: "character/mira".into(),
            slot: "sheet".into(),
            path: "/tiles/0".into(),
            value: json!("x"),
        }));
        assert!(none.is_err());
        // Nor a file that went away.
        std::fs::remove_file(p.root().join("levels/mira.json")).unwrap();
        assert!(set("/tiles/0", json!("x")).is_err());
    }
}
