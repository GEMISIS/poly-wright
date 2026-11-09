use egui::Role;
use egui_kittest::kittest::Queryable;
use panel_spec::EditPolicy;
use serde_json::json;

use super::*;
use crate::tests::{Inputs, ViewBench, item, view_harness};
use crate::view::ViewNeeds;

fn size() -> egui::Vec2 {
    egui::vec2(480.0, 600.0)
}

fn doc(fields: Value) -> ModelSlice {
    ModelSlice::Item {
        item: item("doc", "readme", fields),
    }
}

fn editable(slice: ModelSlice) -> ViewBench {
    let mut bench = ViewBench::new(slice);
    bench.needs = ViewNeeds {
        edits: true,
        ..ViewNeeds::default()
    };
    bench
}

fn edits(harness: &egui_kittest::Harness<'static, ViewBench>) -> Vec<crate::view::FieldEdit> {
    harness
        .state()
        .responses
        .iter()
        .flat_map(|response| response.edits.clone())
        .collect()
}

#[test]
fn the_text_is_a_named_field_the_usual_one_or_the_first_string() {
    let props = serde_json::Map::new();
    let none = Props::new(&props);
    assert_eq!(
        text_of(&doc(json!({"body": "B", "text": "T"})), &none).unwrap(),
        "T"
    );
    assert_eq!(text_of(&doc(json!({"notes": "N"})), &none).unwrap(), "N");
    assert_eq!(
        text_of(&doc(json!({"zzz": 1, "other": "O"})), &none).unwrap(),
        "O"
    );
    assert!(text_of(&doc(json!({"zzz": 1})), &none).is_none());
    let mut named = serde_json::Map::new();
    named.insert("field".into(), json!("title"));
    assert_eq!(
        text_of(
            &doc(json!({"title": "Hi", "text": "T"})),
            &Props::new(&named)
        )
        .unwrap(),
        "Hi"
    );
    // A named field the item lacks is empty text.
    named.insert("field".into(), json!("missing"));
    assert_eq!(
        text_of(&doc(json!({"a": "b"})), &Props::new(&named)).unwrap(),
        ""
    );
    assert_eq!(
        text_of(
            &ModelSlice::Field {
                item: "doc/x".into(),
                path: "/body".into(),
                value: json!("from a field"),
            },
            &none
        )
        .unwrap(),
        "from a field"
    );
    assert_eq!(
        text_of(&ModelSlice::Value { value: json!(5) }, &none).unwrap(),
        "5"
    );
    assert_eq!(
        text_of(&ModelSlice::Value { value: json!("v") }, &none).unwrap(),
        "v"
    );
    assert!(text_of(&ModelSlice::Pending, &none).is_none());
}

#[test]
fn markdown_blocks_draw_and_code_draws_as_code() {
    let text = "# Title\n\n## Sub\n\n### Third\n\nSome **bold**, *slanted*, `code`, [a link](http://x) and ![alt](a.png).\n\n- one\n- two\n\n1. first\n\n> quoted\n\n---\n\n```rust\nlet x = 1;\n```\n\n```mermaid\nflowchart LR\n A-->B\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";
    let bench = ViewBench::new(doc(json!({"body": text})));
    let harness = view_harness(TextDoc, bench, size());
    assert!(harness.query_by_label("Title").is_some());
    assert!(harness.query_by_label("one").is_some());
    assert!(harness.query_by_label("first").is_some());
    assert!(harness.query_by_label("quoted").is_some());
    assert!(harness.query_by_label("let x = 1;").is_some());
    assert!(
        harness.query_by_label("[alt]").is_some()
            || harness.query_by_label_contains("[alt]").is_some()
    );
    assert!(harness.query_by_label("b").is_some());
    assert!(harness.query_by_label("2").is_some());
    // As code: verbatim, no Markdown.
    let bench =
        ViewBench::new(doc(json!({"body": "# not a heading"}))).props(json!({"language": "rust"}));
    let harness = view_harness(TextDoc, bench, size());
    assert!(harness.query_by_label("# not a heading").is_some());
}

#[test]
fn an_asset_slice_shows_its_items_text_and_a_field_that_is_not_text_shows_as_json() {
    let asset = ModelSlice::Asset {
        item: item("doc", "readme", json!({"body": "From the asset"})),
        slot: "text".into(),
    };
    let harness = view_harness(TextDoc, ViewBench::new(asset), size());
    assert!(harness.query_by_label("From the asset").is_some());
    let number = ModelSlice::Field {
        item: "doc/x".into(),
        path: "/n".into(),
        value: json!(42),
    };
    let harness = view_harness(TextDoc, ViewBench::new(number), size());
    assert!(harness.query_by_label("42").is_some());
}

#[test]
fn a_read_only_document_has_no_tabs_or_inputs() {
    let harness = view_harness(
        TextDoc,
        ViewBench::new(doc(json!({"body": "Words"}))),
        size(),
    );
    assert!(harness.query_by_label("Edit").is_none());
    assert!(harness.query_by_role(Role::MultilineTextInput).is_none());
}

#[test]
fn an_editable_document_edits_and_previews() {
    let mut harness = view_harness(TextDoc, editable(doc(json!({"body": "Words"}))), size());
    assert!(harness.query_by_label("Edit").is_some());
    harness.get_text_input("Words").focus();
    harness.run_ok();
    harness.get_text_input("Words").type_text("!");
    harness.run_ok();
    assert!(edits(&harness).is_empty());
    // Leaving the box commits it.
    harness.get_by_label("Preview").click();
    harness.run_ok();
    let made = edits(&harness);
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].item, "doc/readme");
    assert_eq!(made[0].path, "/body");
    assert_eq!(made[0].value, json!("Words!"));
    // The preview shows the text.
    assert!(harness.query_by_role(Role::MultilineTextInput).is_none());
    assert!(
        harness.query_by_label("Words!").is_some() || harness.query_by_label("Words").is_some()
    );
}

#[test]
fn an_unchanged_document_commits_nothing_and_a_new_version_drops_the_draft() {
    let mut harness = view_harness(TextDoc, editable(doc(json!({"body": "Words"}))), size());
    harness.get_text_input("Words").focus();
    harness.run_ok();
    harness.get_by_label("Preview").click();
    harness.run_ok();
    assert!(edits(&harness).is_empty());
    harness.get_by_label("Edit").click();
    harness.run_ok();
    harness.get_text_input("Words").focus();
    harness.run_ok();
    harness.get_text_input("Words").type_text("?");
    harness.run_ok();
    let bench = harness.state_mut();
    if let ModelSlice::Item { item } = &mut bench.slice {
        item.version = 2;
        item.fields.insert("body".into(), json!("Changed"));
    }
    harness.run_ok();
    assert!(harness.text_input("Changed").is_some());
}

#[test]
fn a_field_slice_edits_its_item_and_a_plain_value_is_read_only() {
    let slice = ModelSlice::Field {
        item: "doc/x".into(),
        path: "/body".into(),
        value: json!("Field text"),
    };
    let mut harness = view_harness(TextDoc, editable(slice), size());
    harness.get_text_input("Field text").focus();
    harness.run_ok();
    harness.get_text_input("Field text").type_text("!");
    harness.run_ok();
    harness.get_by_label("Preview").click();
    harness.run_ok();
    assert_eq!(edits(&harness)[0].item, "doc/x");
    let harness = view_harness(
        TextDoc,
        editable(ModelSlice::Value {
            value: json!("Only"),
        }),
        size(),
    );
    assert!(harness.query_by_label("Edit").is_none());
}

#[test]
fn a_refused_policy_makes_a_document_read_only() {
    let mut locked = item("doc", "readme", json!({"body": "Words"}));
    locked.policy = EditPolicy::Locked;
    let harness = view_harness(TextDoc, editable(ModelSlice::Item { item: locked }), size());
    assert!(harness.query_by_label("Edit").is_none());
}

#[test]
fn empty_pending_and_wrong_slices_say_so() {
    let harness = view_harness(TextDoc, ViewBench::new(ModelSlice::Pending), size());
    assert!(harness.query_by_label("Working on it...").is_some());
    let harness = view_harness(
        TextDoc,
        ViewBench::new(ModelSlice::Collection { items: Vec::new() }),
        size(),
    );
    assert!(
        harness
            .query_by_label("view.text_doc cannot show a list of items")
            .is_some()
    );
}

#[test]
fn a_shown_document_is_parsed_once_not_every_frame() {
    let ctx = egui::Context::default();
    let first = super::parsed(&ctx, "# Title\n\nbody");
    let again = super::parsed(&ctx, "# Title\n\nbody");
    assert!(std::sync::Arc::ptr_eq(&first, &again));
    let other = super::parsed(&ctx, "# Other");
    assert!(!std::sync::Arc::ptr_eq(&first, &other));
    assert_eq!(first.len(), 2);
}

/// The project file `scripts/hop.gd` read as an item, at the version
/// `sha256`, holding `text`.
fn script(text: &str, sha256: &str) -> ModelSlice {
    let mut file = item("file", "scripts/hop.gd", json!({"text": text}));
    let mut part = panel_spec::slice::SlicePart::made("content", "scripts/hop.gd", "text/plain");
    part.sha256 = Some(sha256.into());
    file.parts.push(part);
    ModelSlice::Item { item: file }
}

fn file_edits(harness: &egui_kittest::Harness<'static, ViewBench>) -> Vec<FileEdit> {
    harness
        .state()
        .responses
        .iter()
        .flat_map(|response| response.file_edits.clone())
        .collect()
}

/// Focus the input holding `value`, type `more`, and leave it.
fn type_into(harness: &mut egui_kittest::Harness<'static, ViewBench>, value: &str, more: &str) {
    harness.get_text_input(value).focus();
    harness.run_ok();
    if !more.is_empty() {
        harness.get_text_input(value).type_text(more);
        harness.run_ok();
    }
    harness.get_by_label("Preview").click();
    harness.run_ok();
    harness.get_by_label("Edit").click();
    harness.run_ok();
}

#[test]
fn a_project_file_saves_its_whole_text_from_the_version_it_started_from_once() {
    let bench = editable(script("extends Node", "v1")).props(json!({"language": "gdscript"}));
    let mut harness = view_harness(TextDoc, bench, size());
    harness.get_text_input("extends Node").focus();
    harness.run_ok();
    harness.get_text_input("extends Node").type_text("\n#");
    harness.run_ok();
    // Typed in twice: the draft still starts from the version it began at.
    type_into(&mut harness, "extends Node\n#", " hop");
    let made = file_edits(&harness);
    assert_eq!(
        made,
        [FileEdit {
            item: "file/scripts/hop.gd".into(),
            text: "extends Node\n# hop".into(),
            base_sha256: "v1".into(),
        }]
    );
    assert!(edits(&harness).is_empty());
    // Leaving it again, unchanged since, saves nothing more.
    type_into(&mut harness, "extends Node\n# hop", "");
    assert_eq!(file_edits(&harness).len(), 1);
    // The save lands: the draft is the file, and the next edit starts
    // from the new version.
    harness.state_mut().slice = script("extends Node\n# hop", "v2");
    harness.run_ok();
    type_into(&mut harness, "extends Node\n# hop", "!");
    assert_eq!(file_edits(&harness)[1].base_sha256, "v2");
}

#[test]
fn a_saved_draft_whose_file_moved_on_disk_gives_way_to_the_file() {
    let mut harness = view_harness(TextDoc, editable(script("one", "v1")), size());
    type_into(&mut harness, "one", " two");
    assert_eq!(file_edits(&harness).len(), 1);
    // Refused as stale: the file is what another program wrote.
    harness.state_mut().slice = script("theirs", "v9");
    harness.run_ok();
    assert!(harness.text_input("theirs").is_some());
    assert!(harness.text_input("one two").is_none());
}

#[test]
fn a_code_file_is_code_without_a_language_and_prose_files_are_markdown() {
    // Live run 7: a script with no `language` read as Markdown, in a
    // proportional font.
    let harness = view_harness(
        TextDoc,
        ViewBench::new(script("# not a heading", "v1")),
        size(),
    );
    assert!(harness.query_by_label("# not a heading").is_some());
    let file = |path: &str| ModelSlice::Item {
        item: item("file", path, json!({"text": "# Title"})),
    };
    let harness = view_harness(TextDoc, ViewBench::new(file("README.md")), size());
    assert!(harness.query_by_label("Title").is_some());
    for (path, code) in [
        ("scripts/player.gd", true),
        ("project.godot", true),
        ("docs/NOTES.TXT", false),
        ("LICENSE", false),
        (".gitignore", false),
    ] {
        assert_eq!(is_code_file(&file(path)), code, "{path}");
    }
    // Only a project file: another item's text, or a value, is prose.
    let other = ModelSlice::Item {
        item: item("doc", "x.gd", json!({"text": "t"})),
    };
    assert!(!is_code_file(&other));
    assert!(!is_code_file(&ModelSlice::Value { value: json!("t") }));
}

/// Where each text was painted, by its first words.
fn painted(harness: &egui_kittest::Harness<'static, ViewBench>, text: &str) -> egui::Rect {
    harness
        .output()
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(shape) if shape.galley.text().starts_with(text) => {
                Some(shape.visual_bounding_rect())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("{text} is painted"))
}

/// A cell whose text wraps makes its row as tall as the text: the row
/// starts just under the header and what follows starts under the whole
/// row (live run: the wrapped cell started half way down its row and ran
/// out of it, cut off).
#[test]
fn a_wrapped_table_cell_grows_its_row() {
    let long = "a long cell that wraps over several lines because the column is narrow \
                and the words keep coming until they fill three or four lines at least";
    let text = format!("| a | b | c |\n|---|---|---|\n| {long} | short | x |\n\nAfter the table\n");
    let bench = ViewBench::new(doc(json!({"body": text})));
    let harness = view_harness(TextDoc, bench, size());
    let header = painted(&harness, "b");
    let cell = painted(&harness, "a long cell");
    let short = painted(&harness, "short");
    let after = painted(&harness, "After the table");
    assert!(
        cell.height() > 3.0 * short.height(),
        "the cell wraps: {cell:?} vs {short:?}"
    );
    assert!(
        cell.top() >= header.bottom() && cell.top() - header.bottom() < 16.0,
        "the row starts just under the header: {cell:?} under {header:?}"
    );
    assert!(
        short.top() > cell.top() && short.bottom() < cell.bottom(),
        "a short cell sits within the tall row: {short:?} beside {cell:?}"
    );
    assert!(
        after.top() >= cell.bottom() && after.top() - cell.bottom() < 24.0,
        "what follows starts just below the whole row: {after:?} vs {cell:?}"
    );
}
