//! The components that show a file, each as an item's area compiles to
//! it, with its empty state.
//!
//! | Scene | Component | Shows |
//! |---|---|---|
//! | `component-table-file` | `table.file` (`view.table_file`) | a CSV file's rows under its header, numbers to the right, with the tabs a file with number columns has |
//! | `component-table-file-chart` | `table.file` | the same file opened on its chart |
//! | `component-table-file-empty` | `table.file` | a file not made yet, beside one with a header and no rows |
//! | `component-document` | `document` (`view.document`) | a PDF's first page under its facts, its Open button and its pager |
//! | `component-document-empty` | `document` | a PDF not made yet |

use serde_json::json;

use super::{Scene, kit};
use crate::model::Model;

/// A study and the measurements it keeps in a file.
const STUDY: &str = r#"
id: study
name: Study
identity: [title]
fields:
  type: object
  properties:
    title: { type: string }
parts:
  - name: data
    accepts: ["text/csv"]
    many: false
    description: "The measurements, a row a home."
"#;

/// A study's data as a table, as the piece's `table.file` compiles;
/// `rest` is its other props.
fn table_panel(item: &str, rest: &str) -> String {
    kit::single(
        "measurements",
        "Measurements",
        "view.table_file",
        &format!("{{ item: study/{item}, asset: data }}"),
        &format!("    props: {{ label: Data{rest} }}\n"),
    )
}

/// Forty homes: where each is, the year its unit went in, and what was
/// measured there.
fn homes() -> String {
    let places = ["Oslo", "Lund", "Tampere", "Aarhus", "Bergen, Norway"];
    let mut text = "home,place,year,seasonal COP,winter low (C),note\n".to_owned();
    for n in 0..40 {
        let place = places[n % places.len()];
        let cop = 2.4 + (n % 7) as f64 * 0.15;
        let low = -4 - (n % 9) as i32 * 2;
        let note = match n % 6 {
            0 => "\"Defrosts often, says the owner\"",
            3 => "New build",
            _ => "",
        };
        text.push_str(&format!(
            "H{:02},\"{place}\",{},{cop:.2},{low},{note}\n",
            n + 1,
            2018 + n % 6
        ));
    }
    text
}

/// A model with one study holding the homes' measurements.
fn measured() -> Model {
    let model = Model::new(&[STUDY]);
    model.create("study", "nordic", json!({"title": "Nordic homes"}));
    model.asset(
        "study/nordic",
        "data",
        "data/nordic.csv",
        homes().as_bytes(),
    );
    model
}

/// The file as a table.
fn table() -> Scene {
    Scene::script("component-table-file", |stage| {
        kit::open(stage, measured(), &[&table_panel("nordic", "")]);
    })
}

/// The file opened on the chart of its number columns.
fn chart() -> Scene {
    Scene::script("component-table-file-chart", |stage| {
        kit::open(
            stage,
            measured(),
            &[&table_panel("nordic", ", start: chart")],
        );
    })
}

/// A study whose file is not made, over one whose file has a header and
/// nothing under it.
fn empty() -> Scene {
    Scene::script("component-table-file-empty", |stage| {
        let model = Model::new(&[STUDY]);
        model.create("study", "planned", json!({"title": "Planned"}));
        model.create("study", "started", json!({"title": "Started"}));
        model.asset(
            "study/started",
            "data",
            "data/started.csv",
            b"home,place,year\n",
        );
        let yaml = "panel_id: measurements\ntitle: \"Measurements\"\nlayout: { split: { direction: vertical, a: none, b: header } }\ncomponents:\n  - slot: none\n    component: view.table_file\n    bind: { item: study/planned, asset: data }\n    props: { label: Data }\n  - slot: header\n    component: view.table_file\n    bind: { item: study/started, asset: data }\n    props: { label: Data }\n";
        kit::open(stage, model, &[yaml]);
    })
}

/// A source and the paper it is, as published.
const SOURCE: &str = r#"
id: source
name: Source
identity: [title]
fields:
  type: object
  properties:
    title: { type: string }
parts:
  - name: paper
    accepts: ["application/pdf"]
    many: false
    description: "The paper itself."
"#;

/// A source's paper to read, as the piece's `document` compiles.
fn document_panel() -> String {
    kit::single(
        "paper",
        "Paper",
        "view.document",
        "{ item: source/field-study, asset: paper }",
        "    props: { label: Paper }\n",
    )
}

/// A source whose paper is a PDF. The gallery's worker draws its pages
/// itself: what matters here is how the view lays them out.
fn document() -> Scene {
    Scene::script("component-document", |stage| {
        let model = Model::new(&[SOURCE]);
        model.create(
            "source",
            "field-study",
            json!({"title": "Field performance in Nordic homes"}),
        );
        model.asset(
            "source/field-study",
            "paper",
            "papers/field-study.pdf",
            b"%PDF-1.4\n",
        );
        kit::open(stage, model, &[&document_panel()]);
    })
}

/// The same source before its paper is there.
fn document_empty() -> Scene {
    Scene::script("component-document-empty", |stage| {
        let model = Model::new(&[SOURCE]);
        model.create(
            "source",
            "field-study",
            json!({"title": "Field performance in Nordic homes"}),
        );
        kit::open(stage, model, &[&document_panel()]);
    })
}

/// The scenes of the components that show a file.
pub fn scenes() -> Vec<Scene> {
    vec![table(), chart(), empty(), document(), document_empty()]
}
