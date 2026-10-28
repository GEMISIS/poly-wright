//! Slice-operate-replace: the user selects part of an item and asks an
//! agent to change it.
//!
//! 1. **Slice:** the selection is the run's whole write scope
//!    ([`SliceScope`]): the run may change that item alone, and only by
//!    handing back the selection's replacement (`propose_replacement`).
//! 2. **Halo:** the read-only surround the pack asked for goes with it in
//!    the `selection` input ([`crate::panel_host`]'s dispatch).
//! 3. **Operate:** the replacement is shape-checked against the selection
//!    ([`replacement`]): a picture of exactly the selected rectangle (or
//!    mask's size), the same count of characters' worth of text, the same
//!    rows and columns of cells. A misfit is a `ShapeMismatch` the agent
//!    hears at once, to fix.
//! 4. **Replace:** a mechanical splice. On a file it is a working-copy
//!    image layer masked to the region, which the user sees over the file
//!    and saves (or drops) as they like; on a field it is the field set
//!    with the selection spliced, and a note on the item says which part
//!    the agent replaced, so the selection is on record.

use base64::Engine as _;
use panel_spec::error::{ErrorCode, PanelError};
use panel_spec::slice::{EditLayer, LayerKind, Mutation, Region};
use polywright_context::item::ItemRecord;
use polywright_context::kind::KindCatalog;
use polywright_context::stage::{SliceScope, Staged};
use serde_json::{Value, json};

use crate::context_mcp::Run;

/// A replacement: its mutations, the selection it replaces, its note.
pub(crate) type Replacement = (Vec<Mutation>, Region, String);

/// The part of `record` a selection of `region` is in: an image slot for
/// a rectangle or a mask, a text field for a text range, a field of rows
/// for a cell range; `None` when the item has none such (or the selection
/// is of items, not a region of one).
pub(crate) fn slice_scope(
    record: &ItemRecord,
    catalog: &KindCatalog,
    region: &Region,
    halo: Option<f64>,
) -> Option<SliceScope> {
    let item = record.key().to_string();
    let mut scope = SliceScope {
        item,
        slot: None,
        field: None,
        region: region.clone(),
        halo,
    };
    match region {
        Region::Rect { .. } | Region::Mask { .. } => {
            let part = record
                .parts
                .iter()
                .find(|part| part.blob.mime_type.as_str().starts_with("image/"))?;
            scope.slot = Some(part.slot.clone());
        }
        Region::TextRange { .. } | Region::CellRange { .. } => {
            let text = matches!(region, Region::TextRange { .. });
            let properties = catalog
                .get(record.kind.as_str())
                .and_then(|kind| kind.fields.as_ref())
                .and_then(|schema| schema["properties"].as_object())?;
            let (name, _) = properties.iter().find(|(name, property)| {
                let typed = property["type"].as_str();
                let present = record.fields.get(*name);
                match text {
                    true => typed == Some("string") && present.is_some_and(Value::is_string),
                    false => typed == Some("array") && present.is_some_and(Value::is_array),
                }
            })?;
            scope.field = Some(panel_spec::pointer::push("", name));
        }
        Region::TimeRange { .. } | Region::Subset { .. } | Region::NodeSet { .. } => return None,
    }
    Some(scope)
}

/// A `ShapeMismatch`: the replacement is `actual`, not `expected`.
fn mismatch(expected: String, actual: String) -> PanelError {
    PanelError::new(
        ErrorCode::ShapeMismatch,
        "the replacement is not the shape of the selection",
    )
    .expected(expected)
    .actual(actual)
}

/// The replacement `args` hands back for `run`'s slice, shape-checked.
pub(crate) fn replacement(run: &Run, args: &Value) -> Result<Replacement, PanelError> {
    let slice = run.desk.slice.as_ref().ok_or_else(|| {
        PanelError::new(
            ErrorCode::OutOfScope,
            "this run has no selection to replace: propose changes with the other tools",
        )
    })?;
    // One replacement per selection: a second would splice the same
    // part again, over the first.
    let replaced = run
        .staged
        .entries()
        .unwrap_or_default()
        .into_iter()
        .any(|staged| {
            matches!(
                staged,
                Staged::Proposal {
                    selection: Some(_),
                    ..
                }
            )
        });
    if replaced {
        return Err(PanelError::new(
            ErrorCode::OutOfScope,
            "the selection was replaced already: a run hands back one replacement",
        ));
    }
    let note = args["note"].as_str().map_or_else(
        || format!("{} replaced this part", run.desk.agent),
        str::to_owned,
    );
    let mutations = match (&slice.slot, &slice.field) {
        (Some(slot), _) => vec![picture_layer(run, slice, slot, args)?],
        (None, Some(field)) => {
            let set = spliced(run, slice, field, args)?;
            let mark = Mutation::Annotate {
                item: slice.item.clone(),
                note: note.clone(),
                region: Some(slice.region.clone()),
            };
            vec![set, mark]
        }
        (None, None) => {
            return Err(PanelError::new(
                ErrorCode::UnknownSelection,
                "the selection is in no file or field of the item",
            ));
        }
    };
    Ok((mutations, slice.region.clone(), note))
}

/// The image layer that lays `args`'s picture over the selection, masked
/// to it.
fn picture_layer(
    run: &Run,
    slice: &SliceScope,
    slot: &str,
    args: &Value,
) -> Result<Mutation, PanelError> {
    let text = args["base64"].as_str().unwrap_or_default();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(text.trim())
        .map_err(|error| mismatch("a picture, as base64".to_owned(), error.to_string()))?;
    let picture = polywright_context::working::decode(&bytes)
        .map_err(|error| mismatch("a picture, as base64".to_owned(), error))?;
    let (x, y, width, height) = match &slice.region {
        Region::Rect { x, y, w, h } => (*x, *y, *w, *h),
        Region::Mask { width, height, .. } => (0.0, 0.0, f64::from(*width), f64::from(*height)),
        _ => (0.0, 0.0, 0.0, 0.0),
    };
    let (want_w, want_h) = (width.round() as u32, height.round() as u32);
    if (picture.width, picture.height) != (want_w, want_h) {
        return Err(mismatch(
            format!("a {want_w}x{want_h} picture"),
            format!("{}x{}", picture.width, picture.height),
        ));
    }
    let staged = run
        .staged
        .entries()
        .map(|entries| entries.len())
        .unwrap_or(0);
    let layer = EditLayer {
        id: format!("{}-{}", run.desk.run, staged + 1),
        kind: LayerKind::Image,
        payload: json!({
            "base64": text.trim(),
            "x": x.round() as i64,
            "y": y.round() as i64,
            "region": slice.region,
        }),
        visible: true,
    };
    Ok(Mutation::AddEditLayer {
        item: slice.item.clone(),
        slot: slot.to_owned(),
        layer,
    })
}

/// The field `field` with the selection replaced by `args`'s text or rows.
fn spliced(
    run: &Run,
    slice: &SliceScope,
    field: &str,
    args: &Value,
) -> Result<Mutation, PanelError> {
    let key = polywright_context::item::ItemKey::parse(&slice.item)
        .map_err(|message| PanelError::new(ErrorCode::BindingUnresolvable, message))?;
    let record = run
        .store
        .backend()
        .load_item(&key)
        .map_err(|error| PanelError::new(ErrorCode::MutationNotPermitted, error.to_string()))?
        .ok_or_else(|| {
            PanelError::new(
                ErrorCode::BindingUnresolvable,
                format!("there is no item {key}"),
            )
        })?;
    // The selection was made on the item as the run was given it: one
    // changed since would be spliced at the wrong place.
    if run.desk.fed.get(&slice.item) != Some(&record.version) {
        return Err(PanelError::new(
            ErrorCode::MutationNotPermitted,
            format!(
                "{key} changed since the selection was made, so it no longer lines up: nothing \
                 was replaced"
            ),
        ));
    }
    let fields = Value::Object(record.fields);
    let now = fields.pointer(field).cloned().unwrap_or(Value::Null);
    let value = match (&slice.region, now) {
        (Region::TextRange { start, end }, Value::String(text)) => {
            let with = args["text"]
                .as_str()
                .ok_or_else(|| mismatch("text".to_owned(), args.to_string()))?;
            let chars: Vec<char> = text.chars().collect();
            let (start, end) = (*start as usize, *end as usize);
            if start > end || end > chars.len() {
                return Err(mismatch(
                    format!("a range within {} characters", chars.len()),
                    format!("{start}..{end}"),
                ));
            }
            let mut out: String = chars[..start].iter().collect();
            out.push_str(with);
            out.extend(&chars[end..]);
            Value::String(out)
        }
        (
            Region::CellRange {
                row0,
                col0,
                row1,
                col1,
            },
            Value::Array(mut rows),
        ) => {
            let (row0, col0, row1, col1) = (
                *row0 as usize,
                *col0 as usize,
                *row1 as usize,
                *col1 as usize,
            );
            let size = |from: usize, to: usize| to.checked_sub(from).map(|span| span + 1);
            let (Some(rows_wanted), Some(cols_wanted)) = (size(row0, row1), size(col0, col1))
            else {
                return Err(mismatch(
                    "a selection whose first cell comes before its last".to_owned(),
                    format!("{row0},{col0} to {row1},{col1}"),
                ));
            };
            let want = (rows_wanted, cols_wanted);
            let given: Vec<Vec<Value>> = args["rows"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|row| row.as_array().cloned().unwrap_or_default())
                .collect();
            let shape = (given.len(), given.first().map_or(0, Vec::len));
            if shape != want || given.iter().any(|row| row.len() != want.1) {
                return Err(mismatch(
                    format!("{} rows of {} cells", want.0, want.1),
                    format!("{} rows of {} cells", shape.0, shape.1),
                ));
            }
            for (r, row) in given.into_iter().enumerate() {
                let Some(Value::Array(cells)) = rows.get_mut(row0 + r) else {
                    return Err(mismatch(format!("rows to row {row1}"), "fewer".to_owned()));
                };
                if cells.len() <= col1 {
                    cells.resize(col1 + 1, Value::Null);
                }
                for (c, cell) in row.into_iter().enumerate() {
                    cells[col0 + c] = cell;
                }
            }
            Value::Array(rows)
        }
        (region, now) => {
            return Err(mismatch(
                format!("a field a {:?} selection splices", region.shape()),
                now.to_string(),
            ));
        }
    };
    Ok(Mutation::SetField {
        item: slice.item.clone(),
        path: field.to_owned(),
        value,
    })
}

#[cfg(test)]
mod tests;
