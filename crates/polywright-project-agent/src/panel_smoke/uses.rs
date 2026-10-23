//! What a smoke run makes of an editor and of a table: the document an
//! editor saves when it is used, and the tables that show whole records.

use std::collections::BTreeMap;

use pipeui_core::diag::Report;
use pipeui_core::mime::Mime;
use pipeui_core::payload::Payload;
use serde_json::{Value, json};

use super::{Graph, Rule, problem};

/// An error for each table `shown` a row whose cell is an object or a
/// list: a record piped in whole, which the table draws as JSON.
pub(super) fn raw_cells(
    shown: &BTreeMap<(String, String), Value>,
    graph: &Graph,
    report: &mut Report,
) {
    for control in graph
        .controls
        .iter()
        .filter(|control| control.kind == "table")
    {
        let Some(value) = shown.get(&(control.id.clone(), "value".to_owned())) else {
            continue;
        };
        let rows = value.get("rows").unwrap_or(value);
        let raw = rows.as_array().into_iter().flatten().find_map(|row| {
            row.as_object()?
                .iter()
                .find(|(_, cell)| cell.is_object() || cell.is_array())
                .map(|(column, _)| column.clone())
        });
        if let Some(column) = raw {
            report.error(problem(
                Rule::RawCells,
                &control.at,
                format!(
                    "{} shows whole records: its {column} column is JSON, not words",
                    control.label
                ),
                "Shape the rows with a small transform: one row per item, a few columns of plain \
                 text or numbers (its name, a field or two, whether its file is made).",
            ));
        }
    }
}

/// A one-pixel PNG: what a raster in a smoke run saves.
const PIXEL: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae,
    0x42, 0x60, 0x82,
];

/// [`PIXEL`] in base64, as an animation's bundle carries its sheet.
const PIXEL_BASE64: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAACklEQVR4nGMAAQAABQABDQottAAAAABJRU5ErkJggg==";

/// What the editor of `kind` saves in a smoke run: a picture for a
/// raster; for a map or lanes, the document it was `shown`, else a small
/// one with a cell painted or a span placed.
pub(super) fn edited(kind: &str, shown: Option<&Value>) -> Payload {
    let sample = match kind {
        "raster" => {
            let png = Mime::parse("image/png").expect("a well-known type");
            return Payload::new(png, std::sync::Arc::from(PIXEL));
        }
        "tile_grid" => json!({"width": 2, "height": 1, "tile_width": 16, "tile_height": 16,
            "layers": [{"name": "ground", "tiles": [0, -1]}], "objects": []}),
        // An animation saves a bundle, never the document it was shown.
        "animation" => {
            return Payload::json(&json!({"frame_size": "1x1", "fps": 8,
                "states": [{"name": "idle", "loop": true, "frames": 1}],
                "sheet": PIXEL_BASE64}));
        }
        _ => json!({"lanes": [{"id": "v1", "name": "Video", "kind": "any", "spans": [
            {"id": "s1", "src": "media/sample.png", "start": 0, "duration": 1}]}]}),
    };
    Payload::json(shown.unwrap_or(&sample))
}
