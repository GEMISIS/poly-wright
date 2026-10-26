//! What a smoke run makes of an editor and of a table: the document an
//! editor saves when it is used, the tables that show whole records, and
//! the texts and editors that show the word null.

use std::collections::{BTreeMap, BTreeSet};

use pipeui_core::compile::{Compiled, NodeKind};
use pipeui_core::diag::Report;
use pipeui_core::engine::Update;
use pipeui_core::mime::Mime;
use pipeui_core::payload::Payload;
use serde_json::{Value, json};

use super::{Graph, Rule, problem};

/// The elements that show their value as words: a missing value shows in
/// them as the word null or undefined.
const WORDED: [&str; 4] = ["text", "code", "markdown", "text_input"];

/// What `payload` reads as in a text or an editor: text as itself, a JSON
/// string as its content, any other JSON as written.
pub(super) fn worded(payload: &Payload) -> String {
    let text = String::from_utf8_lossy(&payload.data).into_owned();
    match payload.mime.is_json() {
        true => match serde_json::from_str::<Value>(&text) {
            Ok(Value::String(inner)) => inner,
            _ => text,
        },
        false => text,
    }
}

/// An error for each text, code, markdown or text input that `updates`
/// showed the bare word `null` or `undefined` as its value, with the
/// first item picked: a value that never arrived turned into a word, such
/// as a chapter's markdown script read as JSON, which a user sees as the
/// script.
pub(super) fn null_texts(compiled: &Compiled, updates: &[Update], report: &mut Report) {
    let mut nulls = BTreeSet::new();
    for update in updates {
        let Update::Port { node, port, signal } = update else {
            continue;
        };
        let worded_element = compiled.nodes.get(node).is_some_and(
            |n| matches!(&n.kind, NodeKind::Element { kind } if WORDED.contains(&kind.as_str())),
        );
        let shown = signal.payload().map(worded);
        let word = shown.as_deref().map(str::trim);
        if worded_element && port == "value" && matches!(word, Some("null" | "undefined")) {
            nulls.insert(node.clone());
        }
    }
    compiled.doc.ui.walk("/ui", &mut |at, element| {
        let Some(id) = element.id.as_ref().filter(|id| nulls.contains(*id)) else {
            return;
        };
        report.error(problem(
            Rule::NullShown,
            at,
            format!("{id} shows the word null with the first item picked, not the item's value"),
            "A value that never arrived was turned into words. A text part (a markdown \
             script) comes from item_part's content as text: pipe it to the text_input's \
             value, or read it in a transform as inputs.in.text, and show nothing, never \
             null, while there is none.",
        ));
    });
}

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
