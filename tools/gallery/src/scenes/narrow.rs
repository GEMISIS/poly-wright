//! A panel built to run off the side, at a phone's width and beside it at
//! what is left of the window: every element keeps to the panel's width,
//! rows and tabs wrap or scroll inside themselves, and the page scrolls
//! down only.

use eframe::egui::{self, Rect, Ui, UiBuilder, vec2};
use polywright_ui::panel_preview;
use polywright_ui::theme::{Text, colors, space};
use serde_json::{Value, json};

use super::{Kind, Scene};

/// The narrow panel scenes.
pub fn scenes() -> Vec<Scene> {
    vec![Scene {
        name: "panel-narrow",
        kind: Kind::Ui(narrow),
    }]
}

/// The narrow pane's width, in points.
const NARROW: f32 = 360.0;

/// A panel built to run off the side: a row of 20 buttons, 12 tabs, a form
/// with long labels, a 15-column table, a wide Markdown table, a grid of
/// wide children, and code with a 500-character line.
fn hostile() -> Value {
    let buttons: Vec<Value> = (1..=20)
        .map(|at| json!({"kind": "button", "label": format!("Action {at}")}))
        .collect();
    let labels: Vec<String> = (1..=12).map(|at| format!("Tab {at}")).collect();
    let pages: Vec<Value> = labels
        .iter()
        .map(|label| json!({"kind": "text", "text": format!("{label}'s page")}))
        .collect();
    let markdown = "| Service | Owner | What it does | Status |\n|---|---|---|---|\n\
        | api | Sam | Serves the plans to every client, signed in or not | Healthy |\n\
        | worker | Ana | Builds the nightly exports and sends the digest emails | Degraded |\n";
    let label = "A label long enough to wrap across several lines on a narrow panel";
    let schema = json!({"type": "object", "properties": {
        "name": {"type": "string", "title": format!("{label}: name")},
        "watch": {"type": "boolean", "title": format!("{label}: watch")},
        "region": {"enum": ["us", "eu"], "title": format!("{label}: region")}
    }});
    let wide = vec![
        json!({"kind": "text", "text": "Unbreakable".repeat(8)}),
        json!({"kind": "badge", "text": "A badge with far too many words for its cell", "level": "warn"}),
        json!({"kind": "code", "text": "let wide = 1; ".repeat(36)}),
    ];
    json!({"pipeui": 1, "id": "narrow", "title": "Narrow", "schemas": {"cfg": schema},
    "ui": {"kind": "column", "children": [
        {"kind": "row", "children": buttons},
        {"kind": "tabs", "labels": labels, "children": pages},
        {"kind": "form", "id": "f", "schema": "cfg"},
        {"kind": "table", "id": "wide"},
        {"kind": "markdown", "text": markdown},
        {"kind": "grid", "columns": 3, "children": wide},
        {"kind": "code", "text": "let wide = 1; ".repeat(36)}
    ]}})
}

/// The 15-column table's rows.
fn rows() -> Value {
    let rows: Vec<Value> = (1..=4)
        .map(|row| {
            let cells: serde_json::Map<String, Value> = (1..=15)
                .map(|column| {
                    let key = format!("column {column:02}");
                    (key, json!(format!("row {row}, value {column}")))
                })
                .collect();
            Value::Object(cells)
        })
        .collect();
    Value::Array(rows)
}

fn narrow(ui: &mut Ui) {
    let doc = hostile();
    let values = [("wide", "value", rows())];
    let space = ui.available_rect_before_wrap();
    let rest = (space.width() - NARROW - space::S24).max(0.0);
    let panes = [(NARROW, 0.0), (rest, NARROW + space::S24)];
    for (at, (width, left)) in panes.into_iter().enumerate() {
        let rect = Rect::from_min_size(space.min + vec2(left, 0.0), vec2(width, space.height()));
        let builder = UiBuilder::new().max_rect(rect).id_salt(("pane", at));
        ui.scope_builder(builder, |ui| {
            ui.set_clip_rect(rect);
            let note = format!("{} points wide", width.round());
            ui.label(Text::Caption.color(note, colors(ui).text_tertiary));
            ui.add_space(space::S8);
            panel_preview(ui, &doc, &values);
        });
        let line = rect.right() + space::S12;
        if at == 0 {
            let stroke = egui::Stroke::new(1.0, colors(ui).hairline);
            ui.painter().vline(line, rect.y_range(), stroke);
        }
    }
}
